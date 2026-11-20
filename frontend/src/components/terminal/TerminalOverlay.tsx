import { clsx } from 'clsx';
import { History, Plus, Terminal as TerminalIcon, X } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { isTerminalExited, type TerminalRecord } from '../../api/terminals';
import type { Transport } from '../../api/transport';
import { TerminalPane } from './TerminalPane';

interface TerminalOverlayProps {
  open: boolean;
  terminals: TerminalRecord[];
  activeTerminalId: string | null;
  loading: boolean;
  error: string | null;
  transport: Transport;
  onSelectTab: (id: string) => void;
  onCreateTab: () => void;
  onCloseTab: (id: string) => void;
  onRenameTab: (id: string, title: string) => void;
  onToggleSaveHistory: (id: string) => void;
  onTerminalExited: (id: string, code: number | null) => void;
  onCloseOverlay: () => void;
}

const MOBILE_KEYS: { label: string; sequence: string }[] = [
  { label: 'Esc', sequence: '\x1b' },
  { label: 'Tab', sequence: '\t' },
  { label: '↑', sequence: '\x1b[A' },
  { label: '↓', sequence: '\x1b[B' },
  { label: '←', sequence: '\x1b[D' },
  { label: '→', sequence: '\x1b[C' },
];

const HEIGHT_STORAGE_KEY = 'mahcode:terminal-height-vh';
const DEFAULT_HEIGHT_VH = 48;
const MIN_HEIGHT_VH = 20;
const MAX_HEIGHT_VH = 85;

function loadSavedHeightVh(): number {
  try {
    const raw = window.localStorage.getItem(HEIGHT_STORAGE_KEY);
    if (!raw) return DEFAULT_HEIGHT_VH;
    const parsed = Number(raw);
    if (!Number.isFinite(parsed)) return DEFAULT_HEIGHT_VH;
    return Math.min(MAX_HEIGHT_VH, Math.max(MIN_HEIGHT_VH, parsed));
  } catch {
    return DEFAULT_HEIGHT_VH;
  }
}

function saveHeightVh(vh: number): void {
  try {
    window.localStorage.setItem(HEIGHT_STORAGE_KEY, String(Math.round(vh * 10) / 10));
  } catch {
    // Ignore storage quota / privacy mode errors.
  }
}

export function TerminalOverlay({
  open,
  terminals,
  activeTerminalId,
  loading,
  error,
  transport,
  onSelectTab,
  onCreateTab,
  onCloseTab,
  onRenameTab,
  onToggleSaveHistory,
  onTerminalExited,
  onCloseOverlay,
}: TerminalOverlayProps) {
  const [editingId, setEditingId] = useState<string | null>(null);
  const [draftTitle, setDraftTitle] = useState('');
  const [ctrlSticky, setCtrlSticky] = useState(false);
  const [heightVh, setHeightVh] = useState<number>(loadSavedHeightVh);
  const ctrlStickyRef = useRef(false);
  ctrlStickyRef.current = ctrlSticky;
  const sendInputRef = useRef<((data: string) => void) | null>(null);
  const renameInputRef = useRef<HTMLInputElement>(null);
  const sectionRef = useRef<HTMLElement>(null);

  const startResize = useCallback((e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const section = sectionRef.current;
    if (!section) return;
    const top = section.getBoundingClientRect().top;
    let latestVh = heightVh;

    const onMove = (moveEvent: PointerEvent) => {
      const viewportHeight = Math.max(window.innerHeight, 1);
      const nextVh = ((moveEvent.clientY - top) / viewportHeight) * 100;
      latestVh = Math.min(MAX_HEIGHT_VH, Math.max(MIN_HEIGHT_VH, nextVh));
      setHeightVh(latestVh);
    };

    const onUp = () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      window.removeEventListener('pointercancel', onUp);
      saveHeightVh(latestVh);
    };

    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    window.addEventListener('pointercancel', onUp);
  }, [heightVh]);

  useEffect(() => {
    if (editingId) {
      renameInputRef.current?.focus();
      renameInputRef.current?.select();
    }
  }, [editingId]);

  const activeTerminal = terminals.find((t) => t.id === activeTerminalId) ?? null;

  const commitRename = useCallback(() => {
    if (!editingId) return;
    const trimmed = draftTitle.trim();
    if (trimmed) onRenameTab(editingId, trimmed);
    setEditingId(null);
  }, [editingId, draftTitle, onRenameTab]);

  const consumeCtrl = useCallback(() => setCtrlSticky(false), []);

  return (
    <section
      ref={sectionRef}
      aria-label="Project terminal"
      aria-hidden={!open}
      style={{ height: `${heightVh}vh` }}
      className={clsx(
        'absolute inset-x-0 top-0 z-30 flex min-h-[200px] max-h-[85vh] flex-col border-b border-white/10 bg-black/80 shadow-2xl backdrop-blur-md transition-opacity duration-150',
        open ? 'visible opacity-100' : 'pointer-events-none invisible opacity-0',
      )}
    >
      {/* Top tab bar */}
      <div className="flex h-10 shrink-0 items-center gap-1 border-b border-white/10 bg-black/50 px-2">
        <div className="no-scrollbar flex min-w-0 flex-1 items-center gap-1 overflow-x-auto">
          {terminals.map((tab) => {
            const active = tab.id === activeTerminalId;
            const exited = isTerminalExited(tab.status);
            return (
              <div
                key={tab.id}
                className={clsx(
                  'group flex h-7 max-w-[180px] shrink-0 items-center gap-1.5 rounded-md border px-2 text-xs transition-colors',
                  active
                    ? 'border-border bg-surface text-fg'
                    : 'border-transparent text-muted hover:bg-raised hover:text-fg',
                )}
              >
                {editingId === tab.id ? (
                  <input
                    ref={renameInputRef}
                    value={draftTitle}
                    onChange={(e) => setDraftTitle(e.target.value)}
                    onBlur={commitRename}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') {
                        e.preventDefault();
                        commitRename();
                      } else if (e.key === 'Escape') {
                        e.preventDefault();
                        setEditingId(null);
                      }
                    }}
                    className="w-24 rounded bg-raised px-1 text-xs text-fg outline-none ring-1 ring-accent"
                  />
                ) : (
                  <button
                    type="button"
                    onClick={() => onSelectTab(tab.id)}
                    onDoubleClick={() => {
                      setEditingId(tab.id);
                      setDraftTitle(tab.title);
                    }}
                    title={`${tab.title} (double-click to rename)`}
                    className="flex min-w-0 items-center gap-1.5 truncate text-left"
                  >
                    <span
                      className={clsx(
                        'h-1.5 w-1.5 shrink-0 rounded-full',
                        exited ? 'bg-faint' : 'bg-success',
                      )}
                    />
                    <span className="truncate">{tab.title}</span>
                  </button>
                )}
                <button
                  type="button"
                  aria-label={`Close ${tab.title}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    onCloseTab(tab.id);
                  }}
                  className="rounded p-0.5 text-faint hover:bg-raised hover:text-fg"
                >
                  <X className="h-3 w-3" />
                </button>
              </div>
            );
          })}
          <button
            type="button"
            onClick={onCreateTab}
            aria-label="New terminal"
            title="New terminal"
            className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-muted hover:bg-raised hover:text-fg"
          >
            <Plus className="h-3.5 w-3.5" />
          </button>
        </div>

        <div className="flex shrink-0 items-center gap-1">
          {activeTerminal && (
            <button
              type="button"
              onClick={() => onToggleSaveHistory(activeTerminal.id)}
              aria-pressed={activeTerminal.save_history}
              title={
                activeTerminal.save_history
                  ? 'Terminal history is saved across restarts (click to disable)'
                  : 'Terminal history is not saved (click to enable)'
              }
              className={clsx(
                'inline-flex h-7 items-center gap-1 rounded-md border px-2 text-[11px] font-medium transition-colors',
                activeTerminal.save_history
                  ? 'border-accent/40 bg-accent/15 text-accent'
                  : 'border-border bg-surface text-muted hover:bg-raised hover:text-fg',
              )}
            >
              <History className="h-3 w-3" />
              <span className="hidden sm:inline">History</span>
            </button>
          )}
          <button
            type="button"
            onClick={onCloseOverlay}
            aria-label="Close terminal overlay"
            title="Collapse terminal (Ctrl+`)"
            className="inline-flex h-7 items-center gap-1.5 rounded-md px-2 text-[11px] text-muted hover:bg-raised hover:text-fg"
          >
            <kbd className="hidden rounded border border-border bg-surface px-1 font-mono text-[10px] text-faint sm:inline">
              Ctrl+`
            </kbd>
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      {error && (
        <div className="shrink-0 border-b border-danger/30 bg-danger/10 px-3 py-1 text-xs text-danger">
          {error}
        </div>
      )}

      {/* Mounted terminal panes */}
      <div className="relative min-h-0 flex-1 overflow-hidden bg-transparent">
        {terminals.map((tab) => (
          <TerminalPane
            key={tab.id}
            terminalId={tab.id}
            transport={transport}
            visible={open && tab.id === activeTerminalId}
            ctrlStickyRef={ctrlStickyRef}
            onConsumeCtrl={consumeCtrl}
            sendInputRef={tab.id === activeTerminalId ? sendInputRef : undefined}
            onExit={(code) => onTerminalExited(tab.id, code)}
          />
        ))}
        {terminals.length === 0 && (
          <div className="flex h-full flex-col items-center justify-center gap-2 text-xs text-muted">
            <TerminalIcon className="h-5 w-5 text-faint" />
            <span>{loading ? 'Starting terminal…' : 'No open terminals for this project.'}</span>
            {!loading && (
              <button
                type="button"
                onClick={onCreateTab}
                className="rounded-md border border-border bg-surface px-3 py-1 text-xs font-medium text-fg hover:bg-raised"
              >
                New Terminal
              </button>
            )}
          </div>
        )}
      </div>

      {/* Mobile accessory key bar */}
      <div className="flex h-9 shrink-0 items-center gap-1 overflow-x-auto border-t border-white/10 bg-black/60 px-2 sm:hidden">
        {MOBILE_KEYS.slice(0, 2).map((item) => (
          <button
            key={item.label}
            type="button"
            onPointerDown={(e) => e.preventDefault()}
            onClick={() => sendInputRef.current?.(item.sequence)}
            className="h-7 shrink-0 rounded border border-border bg-surface px-2.5 font-mono text-xs text-fg active:bg-raised"
          >
            {item.label}
          </button>
        ))}
        <button
          type="button"
          aria-pressed={ctrlSticky}
          onPointerDown={(e) => e.preventDefault()}
          onClick={() => setCtrlSticky((v) => !v)}
          className={clsx(
            'h-7 shrink-0 rounded border px-2.5 font-mono text-xs transition-colors',
            ctrlSticky
              ? 'border-accent bg-accent text-accent-fg'
              : 'border-border bg-surface text-fg active:bg-raised',
          )}
        >
          Ctrl
        </button>
        {MOBILE_KEYS.slice(2).map((item) => (
          <button
            key={item.label}
            type="button"
            onPointerDown={(e) => e.preventDefault()}
            onClick={() => sendInputRef.current?.(item.sequence)}
            className="h-7 min-w-[32px] shrink-0 rounded border border-border bg-surface px-2 font-mono text-xs text-fg active:bg-raised"
          >
            {item.label}
          </button>
        ))}
      </div>

      {/* Bottom resize handle */}
      <div
        role="separator"
        aria-orientation="horizontal"
        aria-label="Resize terminal height"
        onPointerDown={startResize}
        className="group flex h-2.5 shrink-0 cursor-ns-resize touch-none items-center justify-center bg-black/50 hover:bg-white/5"
      >
        <div className="h-1 w-10 rounded-full bg-white/20 transition-colors group-hover:bg-white/40" />
      </div>
    </section>
  );
}
