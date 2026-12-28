import { useCallback, useEffect, useRef, useState } from 'react';
import type { ApiClient } from '../api/http';
import {
  createTerminal,
  deleteTerminal,
  listTerminals,
  renameTerminal,
  type TerminalRecord,
} from '../api/terminals';

export interface ProjectTerminalsState {
  overlayOpen: boolean;
  activeTerminalId: string | null;
  terminals: TerminalRecord[];
  loading: boolean;
  error: string | null;
}

export interface ProjectTerminalsActions {
  setOverlayOpen: (open: boolean) => void;
  setActiveTerminalId: (id: string | null) => void;
  toggleOverlay: () => void;
  createTab: () => Promise<TerminalRecord | null>;
  closeTab: (id: string) => Promise<void>;
  renameTab: (id: string, title: string) => Promise<void>;
  toggleSaveHistory: (id: string) => Promise<void>;
  markTerminalExited: (id: string, code: number | null) => void;
  reload: () => Promise<void>;
}

/** Picks a valid active terminal id given the updated list and previous selection. */
export function resolveActiveTerminalId(
  terminals: readonly TerminalRecord[],
  currentActiveId: string | null,
): string | null {
  if (terminals.length === 0) return null;
  if (currentActiveId && terminals.some((t) => t.id === currentActiveId)) {
    return currentActiveId;
  }
  return terminals[0]?.id ?? null;
}

/** Upserts a terminal record by id, preserving order or appending. */
export function upsertTerminal(
  terminals: readonly TerminalRecord[],
  record: TerminalRecord,
): TerminalRecord[] {
  const index = terminals.findIndex((t) => t.id === record.id);
  if (index === -1) return [...terminals, record];
  const next = terminals.slice();
  next[index] = record;
  return next;
}

/** Removes a terminal by id and chooses the adjacent fallback active id. */
export function removeTerminalAndSelect(
  terminals: readonly TerminalRecord[],
  id: string,
  currentActiveId: string | null,
): { terminals: TerminalRecord[]; activeTerminalId: string | null } {
  const index = terminals.findIndex((t) => t.id === id);
  const next = terminals.filter((t) => t.id !== id);
  if (next.length === 0) return { terminals: next, activeTerminalId: null };
  if (currentActiveId !== id) {
    return { terminals: next, activeTerminalId: resolveActiveTerminalId(next, currentActiveId) };
  }
  const fallbackIndex = Math.min(Math.max(index, 0), next.length - 1);
  return { terminals: next, activeTerminalId: next[fallbackIndex]?.id ?? null };
}

/** Matches Ctrl+` (all platforms) or Cmd+J (macOS). */
export function isTerminalToggleShortcut(event: {
  key: string;
  code?: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
}): boolean {
  if (event.altKey) return false;
  if (event.ctrlKey && !event.metaKey) {
    return event.key === '`' || event.code === 'Backquote';
  }
  if (event.metaKey && !event.ctrlKey) {
    return event.key.toLowerCase() === 'j';
  }
  return false;
}

/**
 * Matches Cmd+1..Cmd+9 (macOS) to summon the terminal overlay at a 0-based tab index.
 * Returns `null` when the event is not a Cmd+digit summon shortcut.
 */
export function terminalSummonIndex(event: {
  key: string;
  code?: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey?: boolean;
}): number | null {
  if (!event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return null;
  const digit =
    /^[1-9]$/.test(event.key)
      ? Number(event.key)
      : event.code && /^Digit[1-9]$/.test(event.code)
        ? Number(event.code.slice(5))
        : null;
  return digit !== null ? digit - 1 : null;
}

export function useProjectTerminals(
  api: ApiClient,
  projectId: string | null,
  /** Folder new tabs start in: the chat's worktree; absent is the project's. */
  cwd: string | null = null,
): ProjectTerminalsState & ProjectTerminalsActions {
  const [overlayOpen, setOverlayOpen] = useState(false);
  const [activeTerminalId, setActiveTerminalId] = useState<string | null>(null);
  const [terminals, setTerminals] = useState<TerminalRecord[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const fetchTokenRef = useRef(0);
  const projectGenRef = useRef(0);
  const creatingRef = useRef(false);
  const terminalsRef = useRef(terminals);
  terminalsRef.current = terminals;
  const overlayOpenRef = useRef(overlayOpen);
  overlayOpenRef.current = overlayOpen;
  const activeTerminalIdRef = useRef(activeTerminalId);
  activeTerminalIdRef.current = activeTerminalId;

  const reload = useCallback(async () => {
    if (!projectId) {
      setTerminals([]);
      setActiveTerminalId(null);
      setLoading(false);
      setError(null);
      return;
    }
    const token = ++fetchTokenRef.current;
    setLoading(true);
    setError(null);
    try {
      const list = await listTerminals(api, projectId);
      if (token !== fetchTokenRef.current) return;
      const items = Array.isArray(list) ? list : [];
      setTerminals(items);
      setActiveTerminalId((prev) => resolveActiveTerminalId(items, prev));
    } catch (err) {
      if (token !== fetchTokenRef.current) return;
      setError((err as Error).message || 'Failed to load terminals');
    } finally {
      if (token === fetchTokenRef.current) setLoading(false);
    }
  }, [api, projectId]);

  useEffect(() => {
    projectGenRef.current += 1;
    creatingRef.current = false;
    setOverlayOpen(false);
    setActiveTerminalId(null);
    setTerminals([]);
    void reload();
    return () => {
      projectGenRef.current += 1;
      fetchTokenRef.current++;
    };
  }, [projectId, reload]);

  const createTab = useCallback(async (): Promise<TerminalRecord | null> => {
    if (!projectId || creatingRef.current) return null;
    const gen = projectGenRef.current;
    creatingRef.current = true;
    setError(null);
    try {
      const created = await createTerminal(api, projectId, cwd ? { cwd } : undefined);
      if (gen !== projectGenRef.current) return null;
      setTerminals((prev) => upsertTerminal(prev, created));
      setActiveTerminalId(created.id);
      return created;
    } catch (err) {
      if (gen !== projectGenRef.current) return null;
      setError((err as Error).message || 'Failed to create terminal');
      return null;
    } finally {
      if (gen === projectGenRef.current) creatingRef.current = false;
    }
  }, [api, projectId, cwd]);

  const closeTab = useCallback(
    async (id: string) => {
      const gen = projectGenRef.current;
      setError(null);
      try {
        await deleteTerminal(api, id);
        if (gen !== projectGenRef.current) return;
        const next = removeTerminalAndSelect(terminalsRef.current, id, activeTerminalIdRef.current);
        setTerminals(next.terminals);
        setActiveTerminalId(next.activeTerminalId);
      } catch (err) {
        if (gen !== projectGenRef.current) return;
        setError((err as Error).message || 'Failed to close terminal');
      }
    },
    [api],
  );

  const renameTab = useCallback(
    async (id: string, title: string) => {
      const trimmed = title.trim();
      if (!trimmed) return;
      const gen = projectGenRef.current;
      setError(null);
      try {
        const updated = await renameTerminal(api, id, { title: trimmed });
        if (gen !== projectGenRef.current) return;
        setTerminals((prev) => upsertTerminal(prev, updated));
      } catch (err) {
        if (gen !== projectGenRef.current) return;
        setError((err as Error).message || 'Failed to rename terminal');
      }
    },
    [api],
  );

  const toggleSaveHistory = useCallback(
    async (id: string) => {
      const current = terminalsRef.current.find((t) => t.id === id);
      if (!current) return;
      const gen = projectGenRef.current;
      setError(null);
      try {
        const updated = await renameTerminal(api, id, { save_history: !current.save_history });
        if (gen !== projectGenRef.current) return;
        setTerminals((prev) => upsertTerminal(prev, updated));
      } catch (err) {
        if (gen !== projectGenRef.current) return;
        setError((err as Error).message || 'Failed to update terminal history setting');
      }
    },
    [api],
  );

  const markTerminalExited = useCallback((id: string, code: number | null) => {
    setTerminals((prev) =>
      prev.map((t) => (t.id === id ? { ...t, status: { exited: { code } } } : t)),
    );
  }, []);

  const toggleOverlay = useCallback(() => {
    if (!projectId) return;
    if (overlayOpenRef.current) {
      setOverlayOpen(false);
      return;
    }
    setOverlayOpen(true);
    if (terminalsRef.current.length === 0) {
      void createTab();
    } else {
      void reload();
    }
  }, [projectId, createTab, reload]);

  const summonTab = useCallback(
    (index: number) => {
      if (!projectId) return;
      const list = terminalsRef.current;
      if (list.length === 0) {
        setOverlayOpen(true);
        void createTab();
        return;
      }
      const target = list[Math.min(Math.max(index, 0), list.length - 1)];
      if (overlayOpenRef.current && target && activeTerminalIdRef.current === target.id) {
        setOverlayOpen(false);
        return;
      }
      setOverlayOpen(true);
      if (target) setActiveTerminalId(target.id);
      void reload();
    },
    [projectId, createTab, reload],
  );

  useEffect(() => {
    if (!projectId) return;
    const onKeyDown = (event: KeyboardEvent) => {
      const summonIndex = terminalSummonIndex(event);
      if (summonIndex !== null) {
        event.preventDefault();
        event.stopPropagation();
        summonTab(summonIndex);
        return;
      }
      if (!isTerminalToggleShortcut(event)) return;
      event.preventDefault();
      event.stopPropagation();
      toggleOverlay();
    };
    window.addEventListener('keydown', onKeyDown, { capture: true });
    return () => window.removeEventListener('keydown', onKeyDown, { capture: true });
  }, [projectId, toggleOverlay, summonTab]);

  return {
    overlayOpen,
    activeTerminalId,
    terminals,
    loading,
    error,
    setOverlayOpen,
    setActiveTerminalId,
    toggleOverlay,
    createTab,
    closeTab,
    renameTab,
    toggleSaveHistory,
    markTerminalExited,
    reload,
  };
}
