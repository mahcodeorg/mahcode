import { clsx } from 'clsx';
import { ChevronDown, LayoutList } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState, type RefObject } from 'react';
import type { BotView } from '../../../api/bots';
import type { ApiClient } from '../../../api/http';
import type { MahcodeSocket } from '../../../api/ws';
import { useBotContext } from '../../../session/useBotContext';
import type { BackgroundProcess, ModelInfo, SessionRecord } from '../../../api/types';
import { BotOverview, type BotOverviewActions } from './BotOverview';
import type { TranscriptItem } from '../../../session/state';
import type { SummaryProgress } from '../../../session/summaryProgress';
import {
  attachedSessionEntries,
  BOT_CARD_WIDTH,
  CARD_WIDTH,
  mcpRow,
  overviewMode,
  readCollapsed,
  sessionChanges,
  sessionFileChanges,
  subagentEntries,
  transcriptInset,
  writeCollapsed,
} from '../../../session/overviewModel';
import { useSessionMcp } from '../../../session/useSessionMcp';
import { Popover } from '../../ui/Popover';
import { Spinner } from '../../ui/primitives';
import { Elapsed } from '../Elapsed';
import type { ChildRef } from '../tools/subagent';
import type { BotSettingsTab } from './BotSettingsModal';
import { OverviewCard, type OverviewData } from './OverviewCard';
import { OverviewDialogs, useOverviewDialog, type OverviewDialog } from './OverviewDialogs';

function storage(): Storage | null {
  try {
    return typeof localStorage === 'undefined' ? null : localStorage;
  } catch {
    return null;
  }
}

/** Width of the session column, tracked with a ResizeObserver. */
function useWidth(ref: RefObject<HTMLElement | null>): number {
  const [width, setWidth] = useState(0);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    setWidth(el.clientWidth);
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(() => setWidth(el.clientWidth));
    observer.observe(el);
    return () => observer.disconnect();
  }, [ref]);
  return width;
}

/** Scrolls the transcript to a diff card and flashes it. */
function jumpTo(callId: string) {
  const el = document.querySelector<HTMLElement>(`[data-call-id="${CSS.escape(callId)}"]`);
  if (!el) return;
  el.scrollIntoView({ block: 'start', behavior: 'smooth' });
  el.classList.remove('jump-flash');
  void el.offsetWidth;
  el.classList.add('jump-flash');
}

/**
 * Session Overview placement. Wide session columns get a card floating in the
 * transcript's right gutter (collapsible, remembered); narrower ones get a
 * header button opening the same card as a popover (a sheet on phones).
 */
export function useSessionOverview({
  api,
  socket,
  serverId,
  sessionId,
  items,
  columnRef,
  onOpenChild,
  attachedSessions,
  onOpenAttachedSession,
  processes,
  onOpenProcess,
  quota,
  info,
  bot,
  botActions,
  onOpenBotSettings,
  schedulesRefreshKey,
  models,
  compacting = false,
  compactingSince = null,
  compactionProgress = null,
}: {
  api: ApiClient;
  /** Keeps the Bot Context row and viewer current. */
  socket?: MahcodeSocket;
  serverId: string;
  sessionId: string;
  items: TranscriptItem[];
  columnRef: RefObject<HTMLElement | null>;
  onOpenChild: (ref: ChildRef) => void;
  /** Full session list (or attached subset) to derive attached sessions owned by `sessionId`. */
  attachedSessions?: readonly SessionRecord[];
  onOpenAttachedSession?: (sessionId: string) => void;
  /** Background processes of the session (`useSessionProcesses`). */
  processes?: { list: BackgroundProcess[]; tails: Record<string, string> };
  onOpenProcess?: (processId: string) => void;
  quota?: OverviewData['quota'];
  info?: OverviewData['info'];
  /** When set, renders the custom `BotOverview` instead of the generic `OverviewCard`. */
  bot?: BotView | null;
  botActions?: BotOverviewActions;
  onOpenBotSettings?: (tab: BotSettingsTab) => void;
  schedulesRefreshKey?: number;
  models?: readonly ModelInfo[];
  compacting?: boolean;
  compactingSince?: number | null;
  compactionProgress?: SummaryProgress | null;
}) {
  const width = useWidth(columnRef);
  const mode = width > 0 ? overviewMode(width) : 'popover';
  const [collapsed, setCollapsed] = useState(() => readCollapsed(storage()));
  const [popoverOpen, setPopoverOpen] = useState(false);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const mcp = useSessionMcp(api, serverId, sessionId);

  useEffect(() => setPopoverOpen(false), [sessionId, mode]);

  const changes = useMemo(() => sessionChanges(items), [items]);
  const fileChanges = useMemo(() => sessionFileChanges(items), [items]);
  const subagents = useMemo(() => subagentEntries(items), [items]);
  const attached = useMemo(
    () => (attachedSessions ? attachedSessionEntries(attachedSessions, sessionId) : []),
    [attachedSessions, sessionId],
  );
  const openProcess = useCallback(
    (id: string) => {
      setPopoverOpen(false);
      onOpenProcess?.(id);
    },
    [onOpenProcess],
  );
  const openAttached = useCallback(
    (id: string) => {
      setPopoverOpen(false);
      onOpenAttachedSession?.(id);
    },
    [onOpenAttachedSession],
  );
  const compaction = compacting ? { since: compactingSince, progress: compactionProgress } : null;
  const data: OverviewData = {
    compaction,
    changes,
    fileChanges,
    subagents,
    attachedSessions: attached,
    mcp,
    quota,
    info,
    processes: processes && onOpenProcess ? { list: processes.list, tails: processes.tails, onOpen: openProcess } : undefined,
  };
  const running =
    subagents.some((s) => s.state === 'running') ||
    attached.some((s) => s.state === 'running') ||
    (processes?.list ?? []).some((p) => p.status === 'running');
  const mcpFailed = (mcp.data ?? []).some((s) => mcpRow(s).kind === 'failed');

  const setCollapsedPersist = useCallback((next: boolean) => {
    setCollapsed(next);
    writeCollapsed(storage(), next);
  }, []);
  const jump = useCallback((callId: string) => {
    setPopoverOpen(false);
    jumpTo(callId);
  }, []);
  const openChild = useCallback(
    (ref: ChildRef) => {
      setPopoverOpen(false);
      onOpenChild(ref);
    },
    [onOpenChild],
  );

  const indicator =
    running || compacting ? (
      <Spinner className="h-3 w-3 text-accent" />
    ) : mcpFailed ? (
      <span className="h-1.5 w-1.5 rounded-full bg-danger" aria-label="An MCP server failed" />
    ) : null;

  const managedSessions = useMemo(
    () => (attachedSessions && bot ? attachedSessions.filter((s) => s.owner_session_id === bot.session_id) : []),
    [attachedSessions, bot],
  );
  const botContext = useBotContext(api, socket, bot && botActions && bot.context_enabled && !bot.private ? bot.id : null);
  const { dialog, setDialog, closeDialog } = useOverviewDialog(sessionId);
  /** Opening a dialog dismisses the popover, which would otherwise cover it. */
  const openDialog = useCallback(
    (next: OverviewDialog) => {
      setPopoverOpen(false);
      setDialog(next);
    },
    [setDialog],
  );
  const openSettings = (tab: BotSettingsTab) => {
    setPopoverOpen(false);
    onOpenBotSettings?.(tab);
  };
  const renderCard = (cardMode: 'floating' | 'popover', onCollapse?: () => void) =>
    bot && botActions ? (
      <BotOverview
        key={bot.id}
        api={api}
        socket={socket}
        bot={bot}
        mcp={mcp}
        quota={quota}
        mode={cardMode}
        managedSessions={managedSessions}
        models={models}
        actions={botActions}
        onOpenSettings={openSettings}
        onShowAllSessions={() => openDialog({ kind: 'sessions' })}
        onOpenSchedule={(editing, onSaved) => openDialog({ kind: 'schedule', editing, onSaved })}
        botContext={botContext}
        onOpenContext={() => openDialog({ kind: 'context' })}
        onOpenCompaction={() => openDialog({ kind: 'compaction' })}
        schedulesRefreshKey={schedulesRefreshKey}
        isCompacting={compacting}
        compacting={compacting}
        compaction={compaction}
        onCollapse={onCollapse}
      />
    ) : (
      <OverviewCard
        data={data}
        mode={cardMode}
        onJumpToChange={jump}
        onOpenChild={openChild}
        onOpenAttachedSession={openAttached}
        onOpenFile={(file) => openDialog({ kind: 'file', file })}
        onOpenCompaction={() => openDialog({ kind: 'compaction' })}
        onCollapse={onCollapse}
      />
    );

  const isBot = Boolean(bot && botActions);
  const cardWidth = isBot ? BOT_CARD_WIDTH : CARD_WIDTH;

  const openCompaction = useCallback(() => openDialog({ kind: 'compaction' }), [openDialog]);
  const compactingBadge = compacting ? (
    <button
      type="button"
      onClick={openCompaction}
      aria-label="Inspect live compaction"
      title="Inspect live compaction"
      className="pointer-events-auto flex h-8 items-center gap-1.5 rounded-xl border border-border/60 bg-shell px-2.5 text-xs font-medium text-accent shadow-lg shadow-black/10 transition-colors hover:bg-raised hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[rgb(var(--accent))] dark:shadow-black/40"
    >
      <span className="pulse-dot h-1.5 w-1.5 rounded-full bg-working" />
      <span>Compacting</span>
      {compactingSince !== null && <Elapsed since={compactingSince} />}
    </button>
  ) : null;

  let floating = null;
  let inset = 0;
  if (mode === 'floating') {
    inset = collapsed ? 0 : transcriptInset(width, cardWidth);
    floating = (
      <div className="pointer-events-none absolute inset-y-0 right-0 z-[5] flex flex-col items-end p-4" style={{ width: collapsed ? undefined : cardWidth + 32 }}>
        {collapsed ? (
          <div className="flex items-center gap-1.5">
            {compactingBadge}
            <button
              type="button"
              onClick={() => setCollapsedPersist(false)}
              aria-label="Show session overview"
              className="pointer-events-auto flex h-8 items-center gap-2 rounded-xl border border-border/60 bg-shell pl-3.5 pr-2.5 text-[13px] font-medium text-faint shadow-lg shadow-black/10 transition-colors hover:text-fg dark:shadow-black/40"
            >
              Overview
              {indicator}
              <ChevronDown className="h-4 w-4" />
            </button>
          </div>
        ) : (
          <div className="pointer-events-auto flex max-h-full min-h-0 w-full flex-col">
            {renderCard('floating', () => setCollapsedPersist(true))}
          </div>
        )}
      </div>
    );
  }

  const headerButton =
    mode === 'popover' ? (
      <>
        <button
          ref={buttonRef}
          type="button"
          onClick={() => setPopoverOpen((v) => !v)}
          aria-label="Session overview"
          aria-haspopup="dialog"
          aria-expanded={popoverOpen}
          title="Session overview"
          className={clsx(
            'relative inline-flex h-11 w-11 shrink-0 items-center justify-center rounded-lg text-muted transition-colors hover:bg-raised hover:text-fg',
            popoverOpen && 'bg-raised text-fg',
          )}
        >
          <LayoutList className="h-[18px] w-[18px] max-[899px]:h-5 max-[899px]:w-5" />
          {(running || compacting || mcpFailed) && (
            <span className={clsx('absolute right-2 top-2 h-1.5 w-1.5 rounded-full max-[899px]:right-2.5 max-[899px]:top-2.5 max-[899px]:h-2.5 max-[899px]:w-2.5 max-[899px]:ring-2 max-[899px]:ring-panel', running || compacting ? 'pulse-dot bg-working' : 'bg-danger')} aria-hidden />
          )}
        </button>
        {popoverOpen && (
          <Popover anchorRef={buttonRef} onClose={() => setPopoverOpen(false)} side="down" align="end" width={cardWidth + 16} maxHeight={560} label="Session overview">
            {renderCard('popover')}
          </Popover>
        )}
      </>
    ) : null;

  const dialogs = (
    <OverviewDialogs
      dialog={dialog}
      onClose={closeDialog}
      api={api}
      socket={socket}
      sessionId={sessionId}
      bot={bot ?? null}
      botActions={botActions}
      managedSessions={managedSessions}
      botContext={botContext}
      onJumpToChange={jump}
    />
  );

  /** Opens the same popover from elsewhere in the header; null while the card floats. */
  const openPopover = mode === 'popover' ? () => setPopoverOpen(true) : undefined;

  return {
    floating,
    headerButton,
    compactingBadge: mode === 'popover' ? compactingBadge : null,
    openPopover,
    openCompaction,
    dialogs,
    inset,
  };
}
