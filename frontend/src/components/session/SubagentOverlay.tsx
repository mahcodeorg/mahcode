import { ArrowLeft, Bot, Eye, X } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import type { ApiClient } from '../../api/http';
import type { MahcodeSocket } from '../../api/ws';
import { formatDuration } from '../../lib/format';
import type { ChildEventLog } from '../../session/childEventLog';
import type { ActivitySource } from '../../session/activity';
import { initialSessionState, type ChildStatus, type SessionViewState } from '../../session/state';
import { useChildSession } from '../../session/useChildSession';
import { IconButton } from '../ui/primitives';
import { STATUS_TEXT, SubagentGlyph, useNow } from './tools/SubagentRow';
import { isCloseKey, openChildAt, OpenChildContext, popChild, type ChildRef } from './tools/subagent';
import { Transcript } from './Transcript';

function elapsedFor(createdAt: string | undefined, endedAt: string | null | undefined, running: boolean, now: number): number | null {
  const start = createdAt ? Date.parse(createdAt) : NaN;
  if (Number.isNaN(start)) return null;
  const end = running ? now : endedAt ? Date.parse(endedAt) : NaN;
  return Number.isNaN(end) ? null : Math.max(0, end - start);
}

/**
 * Read-only view of a subagent's child session: live transcript with the same
 * rendering as the main view, but no composer (input belongs to the parent).
 * Full-screen on phones, a right-side drawer on wider screens.
 */
export function SubagentOverlay({
  api,
  socket,
  log,
  child,
  depth,
  onBack,
  onCloseAll,
  onOpenNested,
}: {
  api: ApiClient;
  socket: MahcodeSocket;
  log: ChildEventLog | null;
  child: ChildRef;
  /** 0 for the first overlay; deeper levels show a back button. */
  depth: number;
  onBack: () => void;
  onCloseAll: () => void;
  onOpenNested: (ref: ChildRef) => void;
}) {
  const view = useChildSession(api, socket, log, child.sessionId, child.status);
  const { state, record, status } = view;
  const running = status === 'running';
  const now = useNow(running);
  const elapsed = elapsedFor(record?.created_at, record?.status_changed_at, running, now);
  const agent = child.agent ?? record?.title ?? record?.agent ?? 'Subagent';
  const panelRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    panelRef.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (!isCloseKey(event)) return;
      event.preventDefault();
      onBack();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onBack]);

  return createPortal(
    <SubagentOverlayPanel
      panelRef={panelRef}
      childId={child.sessionId}
      agent={agent}
      status={status}
      elapsed={elapsed}
      title={state.title}
      depth={depth}
      loadError={view.loadError}
      state={state}
      onBack={onBack}
      onCloseAll={onCloseAll}
      onOpenNested={onOpenNested}
    />,
    document.body,
  );
}

/** Presentational overlay body (no portal, no data hooks) so it renders in tests. */
export function SubagentOverlayPanel({
  panelRef,
  childId,
  agent,
  status,
  elapsed,
  title,
  depth,
  loadError,
  state,
  onBack,
  onCloseAll,
  onOpenNested,
}: {
  panelRef?: RefObject<HTMLDivElement>;
  childId: string;
  agent: string;
  status: ChildStatus;
  elapsed: number | null;
  title: string | null;
  depth: number;
  loadError: string | null;
  state: Pick<SessionViewState, 'items' | 'retry' | 'loaded'> & Partial<ActivitySource>;
  onBack: () => void;
  onCloseAll: () => void;
  onOpenNested: (ref: ChildRef) => void;
}) {
  return (
    <div
      className="fixed inset-0 z-modal flex justify-end"
      role="dialog"
      aria-modal="true"
      aria-label={`${agent} subagent transcript`}
      data-child-session={childId}
    >
      <button type="button" aria-label="Close subagent view" className="absolute inset-0 hidden cursor-default bg-black/40 md:block" onClick={onCloseAll} />
      <div ref={panelRef} tabIndex={-1} className="relative flex h-full w-full flex-col bg-bg shadow-2xl outline-none md:w-[min(760px,92vw)] md:border-l md:border-border">
        <header className="pt-safe flex shrink-0 items-center gap-2 border-b border-border bg-surface pl-2 pr-1">
          {depth > 0 ? (
            <IconButton label="Back to parent subagent" onClick={onBack}>
              <ArrowLeft className="h-4 w-4" />
            </IconButton>
          ) : (
            <span className="w-1" />
          )}
          <Bot className="h-4 w-4 shrink-0 text-muted" aria-hidden />
          <div className="min-w-0 flex-1 py-2">
            <h2 className="truncate text-sm font-semibold">{agent}</h2>
            <p className="flex items-center gap-1.5 text-xs text-muted" data-status={status}>
              <SubagentGlyph state={status} />
              <span>{STATUS_TEXT[status]}</span>
              {elapsed !== null && <span className="tabular-nums">· {formatDuration(elapsed)}</span>}
              {title && title !== agent && <span className="hidden truncate sm:inline">· {title}</span>}
            </p>
          </div>
          <span className="hidden shrink-0 items-center gap-1 rounded-full bg-raised px-2 py-0.5 text-[11px] text-muted sm:flex">
            <Eye className="h-3 w-3" /> View only
          </span>
          <IconButton label="Close" onClick={onBack}>
            <X className="h-5 w-5" />
          </IconButton>
        </header>
        {loadError && (
          <div className="border-b border-danger/30 bg-danger/5 px-3 py-2 text-center text-xs text-danger">Failed to load subagent: {loadError}</div>
        )}
        <OpenChildContext.Provider value={onOpenNested}>
          <Transcript sessionId={childId} items={state.items} running={status === 'running'} retry={state.retry} loaded={state.loaded} emptyText="No activity yet." activity={{ ...initialSessionState(), ...state }} />
        </OpenChildContext.Provider>
        <p className="pb-safe flex shrink-0 items-center justify-center gap-1.5 border-t border-border px-4 py-2.5 text-center text-xs text-muted">
          <Eye className="h-3.5 w-3.5" /> Subagent sessions are view-only. Input goes to the parent conversation.
        </p>
      </div>
    </div>
  );
}

/** Renders the top of the child-overlay stack and provides the opener for the main transcript. */
export function useSubagentOverlays(api: ApiClient, socket: MahcodeSocket, log: ChildEventLog | null, stack: ChildRef[], setStack: (update: (stack: ChildRef[]) => ChildRef[]) => void) {
  const openFromMain = useCallback((ref: ChildRef) => setStack((s) => openChildAt(s, -1, ref)), [setStack]);
  const back = useCallback(() => setStack(popChild), [setStack]);
  const closeAll = useCallback(() => setStack(() => []), [setStack]);
  const depth = stack.length - 1;
  const top = stack[depth];
  const openNested = useCallback((ref: ChildRef) => setStack((s) => openChildAt(s, depth, ref)), [setStack, depth]);
  const overlay = useMemo(
    () =>
      top ? (
        <SubagentOverlay
          key={top.sessionId}
          api={api}
          socket={socket}
          log={log}
          child={top}
          depth={depth}
          onBack={back}
          onCloseAll={closeAll}
          onOpenNested={openNested}
        />
      ) : null,
    [top, api, socket, log, depth, back, closeAll, openNested],
  );
  return { openFromMain, overlay };
}
