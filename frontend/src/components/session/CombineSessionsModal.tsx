import { GitBranch, Merge, TriangleAlert, X } from 'lucide-react';
import { useEffect, useMemo, useState, type FormEvent } from 'react';
import { createPortal } from 'react-dom';
import type { SessionRecord } from '../../api/types';
import type { WorkspaceRecord } from '../../api/workspaces';
import { sessionTitle } from '../../lib/sessionLabels';
import { Spinner } from '../ui/primitives';
import { ErrorText } from '../ui/ErrorText';

export interface CombineSessionsModalProps {
  open: boolean;
  sessions: readonly SessionRecord[];
  workspaces?: readonly WorkspaceRecord[];
  pending?: boolean;
  error?: string | null;
  onConfirm: (opts: { title?: string; delete_sources: boolean; save_memory: boolean }) => void | Promise<void>;
  onCancel: () => void;
}

/**
 * Modern soft-tonal confirmation modal for combining >= 2 sessions into one.
 * Uses floating shadow + hairline ring elevation matching `SettingsShell`.
 */
export function CombineSessionsModal({
  open,
  sessions,
  workspaces = [],
  pending = false,
  error = null,
  onConfirm,
  onCancel,
}: CombineSessionsModalProps) {
  const [title, setTitle] = useState('');
  const [deleteSources, setDeleteSources] = useState(true);
  const [saveMemory, setSaveMemory] = useState(true);

  useEffect(() => {
    if (!open) return;
    setTitle('');
    setDeleteSources(true);
    setSaveMemory(true);
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !pending) onCancel();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, pending, onCancel]);

  const workspaceMap = useMemo(() => {
    const map = new Map<string, WorkspaceRecord>();
    for (const ws of workspaces) map.set(ws.id, ws);
    return map;
  }, [workspaces]);

  const spansWorktrees = useMemo(() => {
    const wsIds = new Set(sessions.map((s) => s.workspace_id ?? '__none__'));
    return wsIds.size > 1;
  }, [sessions]);

  if (!open) return null;

  const count = sessions.length;
  const placeholderTitle = `Combined session (${count} sessions)`;

  const handleSubmit = (event: FormEvent) => {
    event.preventDefault();
    if (pending || count < 2) return;
    const trimmed = title.trim();
    void onConfirm({
      title: trimmed || undefined,
      delete_sources: deleteSources,
      save_memory: saveMemory,
    });
  };

  const body = (
    <div
      className="kb-dialog fixed inset-0 z-modal flex items-center justify-center p-4 sm:p-6"
      role="dialog"
      aria-modal="true"
      aria-label="Combine sessions"
      data-testid="combine-sessions-modal"
    >
      <button
        type="button"
        aria-label="Close dialog"
        disabled={pending}
        className="absolute inset-0 cursor-default bg-black/55 backdrop-blur-sm"
        onClick={onCancel}
      />
      <form
        onSubmit={handleSubmit}
        className="relative flex max-h-full w-full max-w-lg flex-col overflow-hidden rounded-2xl bg-panel shadow-2xl ring-1 ring-fg/[0.08]"
      >
        <div className="flex shrink-0 items-start justify-between gap-3 px-4 pt-4 pb-3 sm:px-6 sm:pt-5 sm:pb-4">
          <div className="flex items-center gap-3">
            <span
              aria-hidden="true"
              className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-accent/12 text-accent ring-1 ring-accent/20"
            >
              <Merge className="h-4.5 w-4.5" strokeWidth={2} />
            </span>
            <div>
              <h2 className="text-[16px] font-semibold leading-snug text-fg">
                Combine {count} sessions
              </h2>
              <p className="mt-0.5 text-[12.5px] text-muted">
                Summarizes and cross-references these sessions into a single fresh thread.
              </p>
            </div>
          </div>
          <button
            type="button"
            aria-label="Close"
            disabled={pending}
            onClick={onCancel}
            className="flex h-11 w-11 shrink-0 items-center justify-center rounded-full sm:h-8 sm:w-8 bg-fg/[0.05] text-muted transition-colors hover:bg-fg/[0.1] hover:text-fg disabled:opacity-50"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="scroll-thin min-h-0 space-y-4 overflow-y-auto px-4 pb-5 sm:px-6">
          {/* Selected sessions list */}
          <div className="overflow-hidden rounded-xl bg-fg/[0.028] ring-1 ring-fg/[0.055]">
            <div className="flex items-center justify-between px-3.5 py-2 text-[11px] font-semibold tracking-[0.05em] text-faint uppercase">
              <span>Selected sessions ({count})</span>
              {spansWorktrees ? (
                <span className="flex items-center gap-1 font-normal normal-case tracking-normal text-muted">
                  <GitBranch className="h-3 w-3" />
                  Across worktrees
                </span>
              ) : null}
            </div>
            <ul className="scroll-thin max-h-40 space-y-1 overflow-y-auto px-2 pb-2">
              {sessions.map((s) => {
                const ws = s.workspace_id ? workspaceMap.get(s.workspace_id) : undefined;
                const wsLabel = ws ? ws.display_name || ws.name : null;
                return (
                  <li
                    key={s.id}
                    className="flex items-center gap-2 rounded-lg bg-panel/70 px-2.5 py-1.5 text-[12.5px] text-fg ring-1 ring-fg/[0.04]"
                  >
                    <span className="min-w-0 flex-1 truncate font-medium">
                      {sessionTitle(s.title)}
                    </span>
                    {spansWorktrees && wsLabel ? (
                      <span className="shrink-0 rounded-full bg-fg/[0.06] px-2 py-0.5 text-[10.5px] text-muted">
                        {wsLabel}
                      </span>
                    ) : null}
                  </li>
                );
              })}
            </ul>
          </div>

          {/* Optional title */}
          <div className="space-y-1.5">
            <label
              htmlFor="combine-sessions-title"
              className="block text-[12px] font-medium text-fg"
            >
              Title <span className="font-normal text-faint">(optional)</span>
            </label>
            <input
              id="combine-sessions-title"
              type="text"
              value={title}
              disabled={pending}
              onChange={(e) => setTitle(e.target.value)}
              placeholder={placeholderTitle}
              className="w-full rounded-xl bg-fg/[0.035] px-3.5 py-2 text-[13.5px] text-fg placeholder:text-faint ring-1 ring-fg/[0.07] outline-none transition-shadow focus:ring-2 focus:ring-accent/50 disabled:opacity-60"
            />
          </div>

          {/* Options */}
          <div className="space-y-2 rounded-xl bg-fg/[0.028] p-3 ring-1 ring-fg/[0.055]">
            <label className="flex cursor-pointer items-start gap-3 rounded-lg p-1.5 transition-colors hover:bg-fg/[0.03]">
              <input
                type="checkbox"
                checked={deleteSources}
                disabled={pending}
                onChange={(e) => setDeleteSources(e.target.checked)}
                className="mt-0.5 h-4 w-4 shrink-0 rounded accent-accent"
              />
              <span className="min-w-0 flex-1">
                <span className="block text-[13px] font-medium text-fg">
                  Delete source sessions after combining
                </span>
                <span className="block text-[11.5px] text-muted">
                  Uncheck to archive them instead.
                </span>
              </span>
            </label>
            <label className="flex cursor-pointer items-start gap-3 rounded-lg p-1.5 transition-colors hover:bg-fg/[0.03]">
              <input
                type="checkbox"
                checked={saveMemory}
                disabled={pending}
                onChange={(e) => setSaveMemory(e.target.checked)}
                className="mt-0.5 h-4 w-4 shrink-0 rounded accent-accent"
              />
              <span className="min-w-0 flex-1">
                <span className="block text-[13px] font-medium text-fg">
                  Also save lasting knowledge to Memory
                </span>
                <span className="block text-[11.5px] text-muted">
                  Extracts key preferences and conventions into project memory.
                </span>
              </span>
            </label>
          </div>

          {error ? (
            <div
              role="alert"
              className="flex items-start gap-2 rounded-xl bg-danger/10 px-3.5 py-2.5 text-[12.5px] text-danger ring-1 ring-danger/25"
            >
              <TriangleAlert className="mt-0.5 h-4 w-4 shrink-0" aria-hidden />
              <span className="min-w-0 flex-1">
                <ErrorText text={error} onOpen={onCancel} />
              </span>
            </div>
          ) : null}
        </div>

        <div className="flex shrink-0 items-center justify-end gap-2 bg-fg/[0.02] px-4 py-3.5 sm:px-6 ring-1 ring-fg/[0.05]">
          <button
            type="button"
            disabled={pending}
            onClick={onCancel}
            className="inline-flex min-h-11 items-center sm:min-h-[36px] justify-center rounded-lg bg-fg/[0.06] px-4 text-[13px] font-medium text-fg transition-colors hover:bg-fg/[0.1] disabled:cursor-not-allowed disabled:opacity-50"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={pending || count < 2}
            className="inline-flex min-h-11 items-center sm:min-h-[36px] justify-center gap-2 rounded-lg bg-accent px-4 text-[13px] font-medium text-accent-fg transition-colors hover:brightness-110 disabled:cursor-not-allowed disabled:opacity-50"
          >
            {pending ? (
              <span className="flex items-center gap-2">
                <Spinner className="h-3.5 w-3.5" />
                Starting…
              </span>
            ) : (
              `Combine ${count} sessions`
            )}
          </button>
        </div>
      </form>
    </div>
  );

  if (typeof document === 'undefined') return body;
  return createPortal(body, document.body);
}
