import { clsx } from 'clsx';
import { History, Terminal as TerminalIcon, X } from 'lucide-react';
import { useCallback, useEffect, useRef, useState, type CSSProperties } from 'react';
import type { TerminalRecord } from '../../api/terminals';
import type { Transport } from '../../api/transport';
import { copyText } from '../../lib/clipboard';
import { NO_MODIFIERS, type ExtraKeyId, type Modifiers } from '../../lib/termKeys';
import { clampFontSize, loadTouchFontSize, pinchFontSize, saveTouchFontSize } from '../../lib/termTouch';
import { toast } from '../ui/Toast';
import { ExtraKeys } from './ExtraKeys';
import { TerminalMenu } from './TerminalMenu';
import { TerminalPane } from './TerminalPane';
import { TerminalTabs } from './TerminalTabs';
import type { TerminalHandle } from './terminalHandle';
import { useCoarsePointer, useVisualViewport } from './useVisualViewport';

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

const HEIGHT_STORAGE_KEY = 'mahcode:terminal-height-vh';
const DEFAULT_HEIGHT_VH = 48;
const MIN_HEIGHT_VH = 20;
const MAX_HEIGHT_VH = 85;
const DESKTOP_FONT_SIZE = 13;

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

/**
 * Project terminal overlay. On desktop it drops down over the chat column with
 * a resize handle. On touch devices it becomes a full-screen layer pinned to
 * the *visual* viewport, so the tab strip stays below the notch/status bar and
 * the extra-keys bar sits right above the on-screen keyboard. (Previously, as
 * an absolutely positioned drop-down sized in `vh`, iOS scrolled the page to
 * reveal xterm's focused textarea when the keyboard opened, sliding the header
 * and tab strip under the status bar; low-contrast theme colors on the dark
 * overlay made the remaining sliver hard to see.)
 */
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
  const mobile = useCoarsePointer();
  const viewport = useVisualViewport(mobile && open);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [draftTitle, setDraftTitle] = useState('');
  const [modifiers, setModifiers] = useState<Modifiers>(NO_MODIFIERS);
  const [heightVh, setHeightVh] = useState<number>(loadSavedHeightVh);
  const [touchFont, setTouchFont] = useState<number>(loadTouchFontSize);
  const modifiersRef = useRef<Modifiers>(NO_MODIFIERS);
  modifiersRef.current = modifiers;
  const handleRef = useRef<TerminalHandle | null>(null);
  const renameInputRef = useRef<HTMLInputElement>(null);
  const sectionRef = useRef<HTMLElement>(null);
  const pinchStartRef = useRef(touchFont);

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

  // Closing on touch: drop focus so the keyboard hides, and undo any page
  // scroll iOS applied to reveal xterm's textarea (it would hide the header).
  useEffect(() => {
    if (open || !mobile) return;
    const section = sectionRef.current;
    if (section && document.activeElement instanceof HTMLElement && section.contains(document.activeElement)) {
      document.activeElement.blur();
    }
    if (window.scrollY !== 0 || window.scrollX !== 0) window.scrollTo(0, 0);
  }, [open, mobile]);

  const activeTerminal = terminals.find((t) => t.id === activeTerminalId) ?? null;

  const commitRename = useCallback(() => {
    if (!editingId) return;
    const trimmed = draftTitle.trim();
    if (trimmed) onRenameTab(editingId, trimmed);
    setEditingId(null);
  }, [editingId, draftTitle, onRenameTab]);

  const startRename = useCallback((tab: TerminalRecord) => {
    setEditingId(tab.id);
    setDraftTitle(tab.title);
  }, []);

  const consumeModifiers = useCallback(() => setModifiers(NO_MODIFIERS), []);

  const pressKey = useCallback((id: ExtraKeyId) => {
    handleRef.current?.pressKey(id, modifiersRef.current);
    setModifiers(NO_MODIFIERS);
  }, []);

  const toggleModifier = useCallback((id: 'ctrl' | 'alt') => {
    setModifiers((m) => ({ ...m, [id]: !m[id] }));
  }, []);

  const changeFont = useCallback((size: number, persist = true) => {
    const next = clampFontSize(size);
    setTouchFont(next);
    if (persist) saveTouchFontSize(next);
  }, []);

  const touchFontRef = useRef(touchFont);
  touchFontRef.current = touchFont;
  const onPinch = useCallback((phase: 'start' | 'move' | 'end', scale: number) => {
    if (phase === 'start') pinchStartRef.current = touchFontRef.current;
    else if (phase === 'move') changeFont(pinchFontSize(pinchStartRef.current, scale), false);
    else saveTouchFontSize(touchFontRef.current);
  }, [changeFont]);

  const copyScreen = useCallback(async () => {
    const text = handleRef.current?.copyText() ?? '';
    if (!text) {
      toast('Nothing to copy');
      return;
    }
    toast((await copyText(text)) ? 'Copied to clipboard' : 'Copy failed', 'info', 1800);
  }, []);

  const paste = useCallback(async () => {
    let text: string | null = null;
    try {
      if (navigator.clipboard?.readText) text = await navigator.clipboard.readText();
    } catch {
      text = null; // permission denied / unsupported: fall back to a prompt
    }
    if (text === null) text = window.prompt('Paste into terminal');
    if (text) handleRef.current?.paste(text);
  }, []);

  const mobileStyle: CSSProperties | undefined = mobile
    ? viewport
      ? { top: viewport.top, left: viewport.left, width: viewport.width, height: viewport.height }
      : undefined
    : { height: `${heightVh}vh` };

  return (
    <section
      ref={sectionRef}
      aria-label="Project terminal"
      data-no-drawer-swipe
      aria-hidden={!open}
      style={mobileStyle}
      className={clsx(
        'flex flex-col transition-opacity duration-150',
        mobile
          ? clsx(
              'pt-safe fixed z-drawer overscroll-none bg-[#0a0b0e]',
              !viewport && 'inset-0',
            )
          : 'absolute inset-x-0 top-0 z-30 min-h-[200px] max-h-[85vh] border-b border-border/60 bg-black/80 shadow-floating backdrop-blur-md',
        open ? 'visible opacity-100' : 'pointer-events-none invisible opacity-0',
      )}
    >
      <div className={clsx('flex min-h-0 flex-1 flex-col', mobile && 'pl-[var(--safe-left)] pr-[var(--safe-right)]')}>
        <TerminalTabs
          terminals={terminals}
          activeTerminalId={activeTerminalId}
          mobile={mobile}
          editingId={editingId}
          draftTitle={draftTitle}
          renameInputRef={renameInputRef}
          onDraftTitle={setDraftTitle}
          onStartRename={startRename}
          onCommitRename={commitRename}
          onCancelRename={() => setEditingId(null)}
          onSelectTab={onSelectTab}
          onCreateTab={onCreateTab}
          onCloseTab={onCloseTab}
          actions={
            <>
              {mobile && (
                <TerminalMenu
                  fontSize={touchFont}
                  onFontSize={changeFont}
                  onCopy={() => void copyScreen()}
                  onPaste={() => void paste()}
                  onRename={activeTerminal ? () => startRename(activeTerminal) : undefined}
                  saveHistory={activeTerminal?.save_history}
                  onToggleHistory={activeTerminal ? () => onToggleSaveHistory(activeTerminal.id) : undefined}
                />
              )}
              {!mobile && activeTerminal && (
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
                className={clsx(
                  'inline-flex items-center gap-1.5',
                  mobile
                    ? 'h-9 w-10 justify-center rounded-lg text-white/80 active:bg-white/15'
                    : 'h-7 rounded-md px-2 text-[11px] text-muted hover:bg-raised hover:text-fg',
                )}
              >
                {!mobile && (
                  <kbd className="hidden rounded border border-border bg-surface px-1 font-mono text-[10px] text-faint sm:inline">
                    Ctrl+`
                  </kbd>
                )}
                <X className={mobile ? 'h-5 w-5' : 'h-3.5 w-3.5'} />
              </button>
            </>
          }
        />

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
              mobile={mobile}
              fontSize={mobile ? touchFont : DESKTOP_FONT_SIZE}
              modifiersRef={modifiersRef}
              onConsumeModifiers={consumeModifiers}
              handleRef={tab.id === activeTerminalId ? handleRef : undefined}
              onPinch={onPinch}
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

        <ExtraKeys
          modifiers={modifiers}
          onKey={pressKey}
          onToggleModifier={toggleModifier}
          safeBottom={mobile && !viewport?.keyboardOpen}
          className={mobile ? undefined : 'sm:hidden'}
        />
      </div>

      {/* Bottom resize handle (desktop drop-down only) */}
      {!mobile && (
        <div
          role="separator"
          aria-orientation="horizontal"
          aria-label="Resize terminal height"
          onPointerDown={startResize}
          className="group flex h-2.5 shrink-0 cursor-ns-resize touch-none items-center justify-center bg-black/50 hover:bg-white/5"
        >
          <div className="h-1 w-10 rounded-full bg-white/20 transition-colors group-hover:bg-white/40" />
        </div>
      )}
    </section>
  );
}
