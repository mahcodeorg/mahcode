import { WifiOff } from 'lucide-react';
import { Suspense, lazy, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { CombineJobView } from '../../api/combine';
import type { ApiClient } from '../../api/http';
import { searchWorkspaceFiles } from '../../api/filesHttp';
import type { SessionPermissionInfo } from '../../api/permissions';
import { updateSessionPermission } from '../../api/permissionsHttp';
import { transportFor } from '../../api/transportFor';
import type { MigrationPreviewResponse, ModelInfo, SessionRecord, ModelRetry } from '../../api/types';
import type { ConnectionState, MahcodeSocket } from '../../api/ws';
import { queuedMessages } from '../../session/reducer';
import { contextView } from '../../session/telemetry';
import { resolveContextWindow } from '../../session/contextTokens';
import { ChildEventLog } from '../../session/childEventLog';
import { useSession } from '../../session/useSession';
import { useSessionTelemetry } from '../../session/useSessionTelemetry';
import { useSessionProcesses } from '../../session/useSessionProcesses';
import { useProjectTerminals } from '../../session/useProjectTerminals';
import type { AuthView } from '../../session/useAuthState';
import { AuthNotice } from '../servers/AuthNotice';
import { Popover } from '../ui/Popover';
import { DeleteSheet, HandoffSheet, HelpSheet, RenameSheet } from './CommandDialogs';
import { pickDefaultModel } from '../../session/draftSession';
import { browserStore, saveLastModel, type ServerConfig } from '../../store/servers';
import type { Attachment } from '../../lib/attachments';
import { loadMentionCatalog } from '../../lib/mentions';
import { composeWithAttachments } from '../../session/sendAttachments';
import { AttachmentFetcherContext } from './Attachments';
import { SessionImageFetcherContext } from './ImagePreviews';
import { BranchPicker } from './BranchPicker';
import { CombineProgressBanner } from './CombineProgressBanner';
import { Composer } from './Composer';
import { MigrationBanner } from './MigrationBanner';
import { ModelPicker } from './ModelPicker';
import { PermissionModePicker } from './PermissionModePicker';
import { PermissionPrompt, QuestionPrompt } from './Prompts';
import { SessionHeader, type AutomationLink, type OwnerSessionLink } from './SessionHeader';
import { useContextStepSync } from '../../session/useContextStepSync';
import { CompactionProgressCard, compactionCardVisible } from './CompactionProgressCard';
import { SummaryProgressCard } from './SummaryProgressCard';
import { TelemetryChip } from './TelemetryChip';
import { TelemetryPanel, type TelemetryPanelData } from './TelemetryPanel';
import type { BotView } from '../../api/bots';
import type { BotOverviewActions } from './overview/BotOverview';
import { BotSettingsModal, type BotSettingsTab } from './overview/BotSettingsModal';
import { useSessionOverview } from './overview/SessionOverview';
import { useSubagentOverlays } from './SubagentOverlay';
import { ProcessLinkContext, type ProcessLinks } from './processes/parts';
import { AttachedSessionsContext } from './tools/attachedSession';
import { OpenChildContext, type ChildRef } from './tools/subagent';

const TerminalOverlay = lazy(() => import('../terminal/TerminalOverlay').then((m) => ({ default: m.TerminalOverlay })));
const ProcessLogViewer = lazy(() => import('./processes/ProcessLogViewer').then((m) => ({ default: m.ProcessLogViewer })));
import { Transcript } from './Transcript';
import { WaitingOnSessionsBanner, runningManagedSessions } from './WaitingOnSessionsBanner';
import { findModelInfo, modelNeedsPersist } from '../../lib/models';
import { useSlashCommands, type WorkspaceCommandActions } from './useSlashCommands';
import { useTelemetryPanel } from './useTelemetryPanel';
import { useQuota } from '../../session/useQuota';

type Dialog = 'help' | 'rename' | 'delete' | 'handoff' | null;

/** A handoff this client started: the run lives in the session's progress card. */
interface HandoffRun {
  /** Model writing the summary. */
  model: string;
  /** Whether the current session is replaced instead of a new one created. */
  overrideCurrent: boolean;
  /** Current stage line shown under the headline. */
  stage: string;
  /** When the run started (ms since epoch). */
  startedAt: number;
  /** The summary text written so far. */
  text: string;
  /** The model's reasoning about the summary. */
  thinking: string;
  /** Failure message, when the run failed. */
  error: string | null;
  /** Set while the request waits to be repeated. */
  retry?: ModelRetry | null;
  /** Set while the request waits for a free slot. */
  queued?: boolean;
}

export interface SessionPaneProps {
  api: ApiClient;
  socket: MahcodeSocket;
  server: ServerConfig;
  sessionId: string;
  record: SessionRecord | null;
  models: ModelInfo[];
  connection: ConnectionState;
  /** Token rejected / throttled state; replaces the reconnecting banner. */
  auth?: AuthView;
  /** Opens the server form so a rejected token can be replaced. */
  onEditServer?: () => void;
  onOpenMenu: () => void;
  onExpandSidebar?: () => void;
  onSessionChanged: (session: SessionRecord) => void;
  onSelectSession?: (id: string) => void;
  projectPath?: string | null;
  /** Workspace actions for `/new`, `/sessions`, `/refresh-models`, `/exit`. */
  commands?: WorkspaceCommandActions;
  /** Called after `/delete` removed this session on the daemon. */
  onDeleted?: (id: string) => void;
  /** Link back to the automation whose run created this session. */
  automation?: AutomationLink | null;
  /** Link back to the owner session when this session is attached. */
  ownerSession?: OwnerSessionLink | null;
  /** Session list (or attached subset) for the Overview card's Sessions section. */
  attachedSessions?: readonly SessionRecord[];
  /**
   * Desktop tab layout: the tab strip replaces the session header, and the
   * context meter, terminal toggle and project/host move into the Overview.
   * Phones keep the header.
   */
  desktopTabs?: boolean;
  /** Desktop tab layout: open a new project terminal as its own tab. */
  onOpenTerminalTab?: () => void;
  /** When this session is a Project Bot, renders the custom `BotOverview`. */
  bot?: BotView | null;
  botActions?: BotOverviewActions;
  /** Active combine job locking this session, if any. */
  combineJob?: CombineJobView | null;
  onResumeCombine?: (jobId: string) => void;
  onCancelCombine?: (jobId: string) => void;
}

export function SessionPane({
  api,
  socket,
  server,
  sessionId,
  record,
  models,
  connection,
  auth,
  onEditServer,
  onOpenMenu,
  onExpandSidebar,
  onSessionChanged,
  onSelectSession,
  projectPath = null,
  commands,
  onDeleted,
  automation,
  ownerSession,
  attachedSessions,
  desktopTabs = false,
  onOpenTerminalTab,
  bot = null,
  botActions,
  combineJob = null,
  onResumeCombine,
  onCancelCombine,
}: SessionPaneProps) {
  // Registered before useSession subscribes so the post-subscribe status events are seen.
  const live = useSessionTelemetry(socket, sessionId);
  const session = useSession(api, socket, sessionId);
  const { state } = session;
  const [model, setModel] = useState<string | null>(() => pickDefaultModel(record, models, server.id));
  const [userPicked, setUserPicked] = useState(false);
  const lastRecordModelRef = useRef<string | null>(record?.selected_model ?? null);
  const prevSessionIdRef = useRef(sessionId);

  const [pendingMigration, setPendingMigration] = useState<{
    candidateModel: string;
    preview: MigrationPreviewResponse;
    pendingSend: { text: string; attachments: Attachment[] };
    submitting: boolean;
    error: string | null;
  } | null>(null);
  const [composerClearSeq, setComposerClearSeq] = useState(0);
  const previewSeqRef = useRef(0);

  // The handoff run this client started (the daemon also announces it to every
  // other client through the `session_handoff_*` events).
  const [handoffRun, setHandoffRun] = useState<HandoffRun | null>(null);
  // Identifies the latest run so a stale promise cannot touch a newer one.
  const handoffSeqRef = useRef(0);
  useEffect(() => {
    handoffSeqRef.current += 1;
    setHandoffRun(null);
  }, [sessionId]);

  // Sync model on session switch, external record.selected_model changes, or late-arriving catalog.
  useEffect(() => {
    if (prevSessionIdRef.current !== sessionId) {
      prevSessionIdRef.current = sessionId;
      lastRecordModelRef.current = record?.selected_model ?? null;
      setUserPicked(false);
      setPendingMigration(null);
      previewSeqRef.current += 1;
      setModel(pickDefaultModel(record, models, server.id));
      return;
    }

    const recordModel = record?.selected_model ?? null;
    if (recordModel !== lastRecordModelRef.current) {
      lastRecordModelRef.current = recordModel;
      if (recordModel) {
        setModel(recordModel);
        return;
      }
    }

    if (userPicked) return;
    const next = pickDefaultModel(record, models, server.id);
    if (next) setModel(next);
  }, [sessionId, record, models, server.id, userPicked]);

  useEffect(() => {
    if (state.migration) setPendingMigration(null);
  }, [state.migration]);

  // When a daemon-announced handoff (no local run) was first seen here, so the
  // card can show elapsed time.
  const [announcedSince, setAnnouncedSince] = useState<number | null>(null);
  const hasAnnouncedHandoff = state.handoff !== null;
  useEffect(() => {
    setAnnouncedSince(hasAnnouncedHandoff ? Date.now() : null);
  }, [hasAnnouncedHandoff, sessionId]);

  const applyModelChange = useCallback(
    (id: string) => {
      setPendingMigration(null);
      setModel(id);
      setUserPicked(true);
      saveLastModel(browserStore(), server.id, id);
      api
        .updateSession(sessionId, { selected_model: id })
        .then(onSessionChanged)
        .catch(() => undefined);
    },
    [api, sessionId, server.id, onSessionChanged],
  );

  const changeModel = useCallback(
    (id: string) => {
      previewSeqRef.current += 1;
      applyModelChange(id);
    },
    [applyModelChange],
  );

  // Subagent child sessions are view-only (like the TUI); input belongs to the parent.
  const isChild = !!record?.parent_session_id || !!state.parentSessionId;
  const roleUnknown = !record && !state.loaded;
  const activeCombine = combineJob ?? record?.combining ?? null;
  const isCombining = activeCombine !== null;
  const isMigrating = state.migration !== null;
  const isHandingOff = handoffRun !== null || state.handoff !== null;
  // The view's own state is the truth: hydrated from a fresh fetch, then kept by
  // events. The record and bot flags are older snapshots, good only until then.
  const isCompacting = state.compacting || (!state.loaded && Boolean(record?.compacting || bot?.compacting));
  const compactingSince = state.compactingSince ?? (isCompacting ? state.turnStartedAt : null);
  const isBusy = isCombining || isMigrating || isHandingOff || isCompacting;
  const contextBuilding = useContextStepSync(
    api,
    socket,
    session.store,
    bot?.context_enabled ? bot.id : null,
    isCompacting,
    state.compactionSteps?.context?.status ?? null,
  );

  // Descendant events are routed to this subscription; keep them so a child
  // opened mid-run shows its full live transcript.
  const childLog = useMemo(() => new ChildEventLog(sessionId), [sessionId]);
  useEffect(() => socket.onMessage((message) => childLog.record(message)), [socket, childLog]);
  const [childStack, setChildStack] = useState<ChildRef[]>([]);
  useEffect(() => setChildStack([]), [sessionId]);
  const title = state.title ?? record?.title ?? 'Session';
  // Attached sessions (created by the `create_session` tool) open read-only in
  // the same overlay as subagents; "Open session" leaves for the full view.
  const showAttachedSession = useCallback(
    (id: string) => {
      setChildStack(() => []);
      onSelectSession?.(id);
    },
    [onSelectSession],
  );
  const { openFromMain, overlay } = useSubagentOverlays(api, socket, childLog, childStack, setChildStack, {
    ownerTitle: title,
    onOpenSession: showAttachedSession,
    attachedSessions,
  });
  const openAttachedFromOverview = useCallback(
    (id: string) => {
      const owned = attachedSessions?.find((s) => s.id === id);
      openFromMain({ sessionId: id, agent: owned?.title?.trim() || owned?.agent, kind: 'attached' });
    },
    [attachedSessions, openFromMain],
  );
  // Always provided: a session row can open even before the list has it.
  const attachedHost = useMemo(
    () => ({ sessions: attachedSessions ?? [], open: openFromMain }),
    [attachedSessions, openFromMain],
  );
  const subagentList = Object.values(state.subagents);
  const activeSubagents = subagentList.filter((s) => s.status === 'running').length;
  const runningManaged = useMemo(
    () => runningManagedSessions(attachedSessions, sessionId),
    [attachedSessions, sessionId],
  );

  const [dialog, setDialog] = useState<Dialog>(null);
  const [pickerOpen, setPickerOpen] = useState(false);
  const [compactorOpen, setCompactorOpen] = useState(false);
  const [botSettingsTab, setBotSettingsTab] = useState<BotSettingsTab>('general');
  const [schedulesRefreshKey, setSchedulesRefreshKey] = useState(0);
  const handleSchedulesChanged = useCallback(() => setSchedulesRefreshKey((k) => k + 1), []);
  const [savingCompactor, setSavingCompactor] = useState(false);
  const [compactorError, setCompactorError] = useState<string | null>(null);
  const [scrollbarWidth, setScrollbarWidth] = useState(0);
  useEffect(() => {
    setCompactorOpen(false);
    setCompactorError(null);
  }, [sessionId]);
  const openBotSettings = useCallback((tab: BotSettingsTab) => {
    setBotSettingsTab(tab);
    setCompactorError(null);
    setCompactorOpen(true);
  }, []);
  const panel = useTelemetryPanel();
  const chipRef = useRef<HTMLButtonElement>(null);
  const modelInfo = findModelInfo(models, model);
  const modelWindow = resolveContextWindow(state.lastContextWindow, modelInfo?.contextWindowTokens);
  const view = useMemo(() => contextView(state.lastInputTokens, modelWindow, live.compaction), [state.lastInputTokens, modelWindow, live.compaction]);

  const processes = useSessionProcesses({ api, socket, sessionId });
  const projectId = record?.project_id ?? null;
  const terminals = useProjectTerminals(api, projectId);
  const transport = useMemo(() => transportFor(server), [server]);
  const [openProcessId, setOpenProcessId] = useState<string | null>(null);
  useEffect(() => setOpenProcessId(null), [sessionId]);
  const closeProcess = useCallback(() => setOpenProcessId(null), []);
  const processLinks = useMemo<ProcessLinks>(() => {
    const byCall = new Map(processes.list.filter((p) => p.tool_call_id).map((p) => [p.tool_call_id as string, p]));
    return { byCallId: (callId) => byCall.get(callId), open: setOpenProcessId };
  }, [processes.list]);
  const openProcess = processes.list.find((p) => p.id === openProcessId) ?? null;

  const columnRef = useRef<HTMLDivElement>(null);
  const quota = useQuota({ api, socket, selectedModel: model });
  const quotaData = quota.state.provider
    ? {
        provider: quota.state.provider,
        snapshot: quota.state.snapshot,
        stale: quota.state.stale,
        loading: quota.state.loading,
        onRefresh: quota.refresh,
      }
    : null;
  const overview = useSessionOverview({
    api,
    socket,
    serverId: server.id,
    sessionId,
    items: state.items,
    columnRef,
    onOpenChild: openFromMain,
    attachedSessions,
    onOpenAttachedSession: openAttachedFromOverview,
    processes,
    onOpenProcess: setOpenProcessId,
    quota: quotaData,
    bot,
    botActions,
    onOpenBotSettings: openBotSettings,
    schedulesRefreshKey,
    models,
    compacting: isCompacting,
    info: desktopTabs
      ? {
          view,
          onOpenContext: panel.toggle,
          terminal: onOpenTerminalTab ? { onOpen: onOpenTerminalTab } : null,
          projectPath,
          serverName: server.name,
          connection,
          automation,
          ownerSession,
        }
      : null,
  });


  const rename = useCallback(
    (next: string) => api.updateSession(sessionId, { title: next }).then(onSessionChanged),
    [api, sessionId, onSessionChanged],
  );
  const { notify } = session;
  const fetchAttachment = useCallback((sid: string, name: string) => api.getAttachment(sid, name), [api]);
  const fetchSessionImage = useCallback((sid: string, path: string) => api.fetchSessionImage(sid, path), [api]);
  const deliverMessage = useCallback(
    (text: string, attachments: Attachment[], effectiveModel: string | null): boolean | Promise<boolean> => {
      if (effectiveModel && modelNeedsPersist(record?.selected_model, effectiveModel)) {
        api.updateSession(sessionId, { selected_model: effectiveModel }).then(onSessionChanged).catch(() => undefined);
      }
      if (attachments.length === 0) return session.send(text, effectiveModel);
      return composeWithAttachments(api, sessionId, text, attachments).then(
        (content) => session.send(content, effectiveModel),
        (error: Error) => {
          notify(`Image upload failed: ${error.message}`, 'error');
          return false;
        },
      );
    },
    [api, sessionId, session, notify, record?.selected_model, onSessionChanged],
  );

  const confirmMigration = useCallback(
    (strategy: 'as_is' | 'summarize', summaryModel: string | null) => {
      if (!pendingMigration) return;
      const { candidateModel, pendingSend } = pendingMigration;
      setPendingMigration((prev) => (prev ? { ...prev, submitting: true, error: null } : null));
      api
        .updateSession(sessionId, {
          selected_model: candidateModel,
          migration_strategy: strategy,
          ...(strategy === 'summarize' && summaryModel ? { migration_summary_model: summaryModel } : {}),
        })
        .then((updated) => {
          setModel(candidateModel);
          setUserPicked(true);
          saveLastModel(browserStore(), server.id, candidateModel);
          setPendingMigration(null);
          onSessionChanged(updated);
          setComposerClearSeq((n) => n + 1);
          void deliverMessage(pendingSend.text, pendingSend.attachments, candidateModel);
        })
        .catch((error: Error) => {
          setPendingMigration((prev) =>
            prev ? { ...prev, submitting: false, error: error.message || 'Failed to update session' } : null,
          );
        });
    },
    [api, sessionId, server.id, pendingMigration, onSessionChanged, deliverMessage],
  );

  const sendMessage = useCallback(
    async (text: string, attachments: Attachment[]): Promise<boolean> => {
      if (model) {
        const seq = ++previewSeqRef.current;
        try {
          const preview = await api.getMigrationPreview(sessionId, model);
          if (seq !== previewSeqRef.current) return false;
          if (preview.required) {
            setPendingMigration({
              candidateModel: model,
              preview,
              pendingSend: { text, attachments },
              submitting: false,
              error: null,
            });
            return false;
          }
        } catch (error) {
          if (seq !== previewSeqRef.current) return false;
          console.warn('Migration preview failed; sending message directly:', error);
        }
      }
      return deliverMessage(text, attachments, model);
    },
    [api, sessionId, model, deliverMessage],
  );
  const ui = useMemo(
    () => ({
      openModelPicker: () => setPickerOpen(true),
      openHandoff: () => setDialog('handoff'),
      openHelp: () => setDialog('help'),
      openRename: () => setDialog('rename'),
      openDelete: () => setDialog('delete'),
      rename: (next: string) => void rename(next).catch((e: Error) => notify(`Rename failed: ${e.message}`, 'error')),
    }),
    [rename, notify],
  );
  const noop = useMemo<WorkspaceCommandActions>(
    () => ({
      newSession: async () => undefined,
      handoff: async () => undefined,
      showSessions: () => undefined,
      refreshModels: async () => models.length,
      exit: () => undefined,
    }),
    [models.length],
  );

  const startHandoff = useCallback(
    (selected: string, overrideCurrent: boolean) => {
      setDialog(null);
      const runId = ++handoffSeqRef.current;
      setHandoffRun({
        model: selected,
        overrideCurrent,
        stage: `Summarizing with ${selected}…`,
        startedAt: Date.now(),
        text: '',
        thinking: '',
        error: null,
      });
      void (commands ?? noop)
        .handoff(selected, overrideCurrent, (event) => {
          if (event.type === 'status') {
            if (event.stage === 'replacing_session') {
              setHandoffRun((prev) => (prev ? { ...prev, stage: 'Replacing current session…' } : prev));
            } else if (event.stage === 'creating_session') {
              setHandoffRun((prev) => (prev ? { ...prev, stage: 'Creating new session…' } : prev));
            } else if (event.stage === 'streaming') {
              setHandoffRun((prev) =>
                prev ? { ...prev, stage: `Summarizing with ${event.model ?? selected}…` } : prev,
              );
            }
          } else if (event.type === 'thinking') {
            setHandoffRun((prev) => (prev ? { ...prev, thinking: prev.thinking + event.delta, retry: null, queued: false } : prev));
          } else if (event.type === 'delta') {
            setHandoffRun((prev) => (prev ? { ...prev, text: prev.text + event.delta, retry: null, queued: false } : prev));
          } else if (event.type === 'queued') {
            setHandoffRun((prev) => (prev ? { ...prev, queued: event.waiting } : prev));
          } else if (event.type === 'retry') {
            setHandoffRun((prev) =>
              prev
                ? {
                    ...prev,
                    ...(event.discard ? { text: '', thinking: '' } : {}),
                    retry: event,
                  }
                : prev,
            );
          }
        })
        .then(() => {
          if (handoffSeqRef.current === runId) setHandoffRun(null);
        })
        .catch((error: Error) => {
          if (handoffSeqRef.current !== runId) return;
          setHandoffRun((prev) =>
            prev ? { ...prev, error: error.message || 'Handoff failed', stage: '' } : prev,
          );
        });
    },
    [commands, noop],
  );

  const loadMentions = useCallback(() => loadMentionCatalog(api, sessionId), [api, sessionId]);
  const workspaceId = record?.workspace_id ?? null;
  const searchFiles = useMemo(
    () =>
      workspaceId
        ? (q: string) => searchWorkspaceFiles(api.workspaceClient(), workspaceId, { q, limit: 20 })
        : undefined,
    [api, workspaceId],
  );
  const runCommand = useSlashCommands({ session, model, watchdog: live.watchdog, workspace: commands ?? noop, ui });

  // The handoff card: this client's own run first, otherwise the run the
  // daemon announced (another client, or a reconnect).
  const handoffCard = useMemo(() => {
    const run = handoffRun;
    if (!run && !state.handoff) return null;
    const headline = run
      ? run.overrideCurrent
        ? 'Replacing this session with a handoff summary'
        : 'Handing off to a new session'
      : state.handoff?.override_current
        ? 'Replacing this session with a handoff summary'
        : 'Handing off to a new session';
    const modelLabel = run?.model ?? state.handoff?.model ?? '';
    const stage = run?.stage ?? `Summarizing with ${modelLabel}…`;
    const preview = run
      ? { text: run.text, thinking: run.thinking, retry: run.retry, queued: run.queued }
      : (state.summaryPreview ?? { text: '', thinking: '' });
    return (
      <SummaryProgressCard
        testId="handoff-progress-card"
        headline={headline}
        subline={stage}
        startedAt={run?.startedAt ?? announcedSince ?? undefined}
        preview={preview}
        error={run?.error ?? null}
        footnote="The chat is locked until the handoff finishes."
        onDismiss={() => setHandoffRun(null)}
      />
    );
  }, [handoffRun, announcedSince, state.handoff, state.summaryPreview]);

  const telemetryData: TelemetryPanelData = {
    view,
    usage: state.usage,
    live,
    model,
    agent: record?.agent ?? null,
    projectPath,
    running: state.running,
    compacting: isCompacting,
    turnStartedAt: state.turnStartedAt,
    createdAt: record?.created_at ?? null,
    subagents: { total: subagentList.length, running: activeSubagents },
    connected: connection === 'open',
    quota: quota.state.provider
      ? {
          provider: quota.state.provider,
          snapshot: quota.state.snapshot,
          stale: quota.state.stale,
          loading: quota.state.loading,
          onRefresh: quota.refresh,
        }
      : null,
  };
  const telemetryPanel = (
    <TelemetryPanel
      data={telemetryData}
      pinned={panel.pinned}
      canPin={panel.canPin}
      onTogglePin={panel.togglePin}
      onClose={panel.close}
      onCompact={() => runCommand('/compact')}
      onWatchdog={(on) => runCommand(`/watchdog ${on ? 'on' : 'off'}`)}
    />
  );

  const prompts = (
    <>
      {state.permissions.map((prompt) => (
        <PermissionPrompt key={prompt.request_id} prompt={prompt} onDecide={(d) => session.answerPermission(prompt.request_id, d)} />
      ))}
      {state.question && <QuestionPrompt key={state.question.callId} question={state.question} onAnswer={session.answerQuestion} />}
    </>
  );
  const hasPrompts = state.permissions.length > 0 || state.question !== null;

  return (
    <AttachmentFetcherContext.Provider value={fetchAttachment}>
    <SessionImageFetcherContext.Provider value={fetchSessionImage}>
    <div className="flex min-h-0 flex-1 flex-col">
      {!desktopTabs && <SessionHeader
        title={title}
        agent={record?.agent}
        running={state.running}
        compacting={isCompacting}
        compactingSince={compactingSince}
        turnStartedAt={state.turnStartedAt}
        activeSubagents={activeSubagents}
        overview={overview.headerButton}
        telemetry={
          <TelemetryChip
            ref={chipRef}
            view={view}
            watchdog={live.watchdog}
            compacting={isCompacting}
            open={panel.open || panel.docked}
            onClick={panel.toggle}
          />
        }
        model={model}
        projectPath={projectPath}
        serverName={server.name}
        connection={connection}
        onStop={session.cancel}
        onOpenMenu={onOpenMenu}
        onExpandSidebar={onExpandSidebar}
        automation={automation}
        ownerSession={ownerSession}
        terminalOpen={terminals.overlayOpen}
        terminalCount={terminals.terminals.length}
        onToggleTerminal={projectId ? terminals.toggleOverlay : undefined}
      />}
      {auth && auth.state.kind !== 'ok' ? (
        <AuthNotice state={auth.state} now={auth.now} relay={server.kind === 'relay'} onEditServer={onEditServer} />
      ) : connection !== 'open' && (
        <div className="flex items-center justify-center gap-2 border-b border-warn/30 bg-warn/10 px-3 py-1.5 text-xs text-fg">
          <WifiOff className="h-3.5 w-3.5 text-warn" />
          {connection === 'connecting' ? 'Connecting to live updates…' : 'Disconnected, reconnecting…'}
        </div>
      )}
      {session.loadError && (
        <div className="border-b border-danger/30 bg-danger/5 px-3 py-2 text-center text-xs text-danger">
          Failed to load history: {session.loadError}{' '}
          <button type="button" className="underline" onClick={session.reload}>
            Retry
          </button>
        </div>
      )}
      <div className="relative flex min-h-0 flex-1 flex-col">
      {projectId && (terminals.overlayOpen || terminals.terminals.length > 0) && (
        <Suspense fallback={null}>
          <TerminalOverlay
            open={terminals.overlayOpen}
            terminals={terminals.terminals}
            activeTerminalId={terminals.activeTerminalId}
            loading={terminals.loading}
            error={terminals.error}
            transport={transport}
            onSelectTab={terminals.setActiveTerminalId}
            onCreateTab={() => void terminals.createTab()}
            onCloseTab={(id) => void terminals.closeTab(id)}
            onRenameTab={(id, nextTitle) => void terminals.renameTab(id, nextTitle)}
            onToggleSaveHistory={(id) => void terminals.toggleSaveHistory(id)}
            onTerminalExited={terminals.markTerminalExited}
            onCloseOverlay={() => terminals.setOverlayOpen(false)}
          />
        </Suspense>
      )}
      <div className="flex min-h-0 flex-1">
      <div className="flex min-w-0 flex-1 flex-col">
      <div ref={columnRef} className="relative flex min-h-0 flex-1 flex-col">
        <AttachedSessionsContext.Provider value={attachedHost}>
        <OpenChildContext.Provider value={openFromMain}>
          <ProcessLinkContext.Provider value={processLinks}>
          <Transcript
            sessionId={sessionId}
            sessionStore={session.store}
            items={state.items}
            running={state.running}
            retry={state.retry}
            loaded={state.loaded}
            footer={hasPrompts ? prompts : undefined}
            insetRight={overview.inset}
            activity={
              processes.list.length > 0
                ? { ...state, compacting: isCompacting, processes: processes.list }
                : { ...state, compacting: isCompacting }
            }
            hasMoreHistory={state.hasMoreHistory}
            loadingOlder={session.loadingOlder}
            onLoadMore={session.loadOlderHistory}
            onTrimToLatest={session.trimHistory}
            onContinue={record?.status === 'faulted' ? () => void sendMessage('continue', []) : undefined}
            onScrollbarWidth={setScrollbarWidth}
            onOpenSession={onSelectSession ? showAttachedSession : undefined}
            bot={bot}
            model={model}
            onOpenCompactorSettings={bot && botActions ? () => openBotSettings('compaction') : undefined}
          />
          </ProcessLinkContext.Provider>
        </OpenChildContext.Provider>
        </AttachedSessionsContext.Provider>
        {overview.floating}
        {desktopTabs && (
          <>
            {/* Anchor for the telemetry popover now that the chip lives in the Overview. */}
            <span ref={chipRef} aria-hidden className="pointer-events-none absolute right-6 top-3 h-0 w-0" />
            {overview.headerButton && <div className="absolute right-2 top-2 z-[5]">{overview.headerButton}</div>}
          </>
        )}
      </div>
      <div style={overview.inset + scrollbarWidth > 0 ? { paddingRight: overview.inset + scrollbarWidth } : undefined}>
      {isChild ? (
        <p className="pb-safe border-t border-border px-4 py-3 text-center text-xs text-muted">
          Subagent sessions are view-only. Send input from the parent session.
        </p>
      ) : (
        <>
          <MigrationBanner
            active={state.migration}
            preview={pendingMigration?.preview ?? null}
            models={models}
            submitting={pendingMigration?.submitting ?? false}
            error={pendingMigration?.error ?? null}
            onConfirm={confirmMigration}
            onDismiss={() => setPendingMigration(null)}
            onCancel={session.cancel}
            summaryPreview={state.summaryPreview}
          />
          {activeCombine ? (
            <CombineProgressBanner
              job={activeCombine}
              onResume={onResumeCombine}
              onCancel={onCancelCombine}
            />
          ) : null}
          {handoffCard}
          {!state.running && runningManaged.length > 0 && (
            <WaitingOnSessionsBanner
              sessions={runningManaged}
              onOpenSession={onSelectSession ? showAttachedSession : undefined}
            />
          )}
          {compactionCardVisible(isCompacting, state.compactionSteps) ? (
            <CompactionProgressCard
              preview={state.summaryPreview}
              startedAt={compactingSince}
              compacting={isCompacting}
              steps={state.compactionSteps}
              contextEnabled={bot?.context_enabled === true}
              contextBuilding={contextBuilding}
              onDismiss={() => session.store.dispatch({ type: 'dismiss_compaction_steps' })}
            />
          ) : null}
          {/* --- E6-W1: Composer queue/steer + permission mode wiring --- */}
          {(() => {
            const permissionInfo = record as (SessionRecord & Partial<SessionPermissionInfo>) | null;
            const queued = queuedMessages(state);
            return (
              <Composer
                key={`${server.id}:${sessionId}`}
                draftKey={`mahcode.draft.${server.id}.${sessionId}`}
                running={state.running}
                disabled={connection !== 'open' || roleUnknown || isBusy}
                placeholder={
                  isCombining
                    ? 'Combining sessions… chat is locked until it finishes or is cancelled'
                    : isCompacting
                      ? 'Compacting session… chat is locked until it finishes'
                      : isHandingOff
                        ? 'Handing off… chat is locked until it finishes'
                        : isMigrating
                          ? 'Migrating session… chat is locked until it finishes'
                          : connection !== 'open'
                            ? 'Waiting for connection…'
                            : undefined
                }
                onSend={sendMessage}
                onQueue={sendMessage}
                onSteer={sendMessage}
                queuedMessages={queued}
                onSteerQueued={session.steerQueued}
                onEditQueued={(key) => session.removeQueued(key)}
                onRemoveQueued={session.removeQueued}
                onStop={session.cancel}
                onCommand={runCommand}
                loadMentions={loadMentions}
                searchFiles={searchFiles}
                clearSeq={composerClearSeq}
                permissionPicker={
                  <PermissionModePicker
                    value={permissionInfo?.permission_mode}
                    effectiveMode={permissionInfo?.effective_permission_mode}
                    permissionModes={permissionInfo?.permission_modes}
                    disabled={connection !== 'open' || isBusy}
                    onChange={(mode) => {
                      void updateSessionPermission(api, sessionId, { permission_mode: mode })
                        .then(onSessionChanged)
                        .catch(() => undefined);
                    }}
                  />
                }
                lowPriorityToolbar={
                  <div className="flex items-center gap-1.5">
                    <BranchPicker
                      api={api}
                      sessionId={sessionId}
                      disabled={connection !== 'open' || isBusy}
                      running={state.running}
                      workingDir={record?.working_dir}
                      onSessionChanged={onSessionChanged}
                      onSelectSession={onSelectSession}
                    />
                  </div>
                }
                leftToolbar={
                  <ModelPicker models={models} value={model} onChange={changeModel} placement="up" open={pickerOpen} onOpenChange={setPickerOpen} disabled={isBusy} className="min-w-0 shrink" />
                }
              />
            );
          })()}
          {/* --- /E6-W1 --- */}
        </>
      )}
      </div>
      </div>
      {panel.docked && <aside className="flex w-80 shrink-0 flex-col border-l border-border/60 bg-panel">{telemetryPanel}</aside>}
      </div>
      </div>
      {panel.open && (
        <Popover anchorRef={chipRef} onClose={panel.close} side="down" align="end" width={340} maxHeight={640} label="Session telemetry">
          {telemetryPanel}
        </Popover>
      )}
      {overlay}
      {openProcess && (
        <Suspense fallback={null}>
          <ProcessLogViewer
            key={openProcess.id}
            api={api}
            process={openProcess}
            tail={processes.tails[openProcess.id]}
            onClose={closeProcess}
            onUpdate={processes.upsert}
          />
        </Suspense>
      )}
      {dialog === 'help' && <HelpSheet onClose={() => setDialog(null)} />}
      {dialog === 'rename' && <RenameSheet initial={title} onClose={() => setDialog(null)} onRename={(next) => rename(next).then(() => undefined)} />}
      {dialog === 'delete' && (
        <DeleteSheet
          title={title}
          onClose={() => setDialog(null)}
          onDelete={() => api.deleteSession(sessionId).then(() => onDeleted?.(sessionId))}
        />
      )}
      {dialog === 'handoff' && (
        <HandoffSheet
          models={models}
          currentModel={model}
          loadCachedModel={() => api.getHandoffModel().then((r) => r.model)}
          onClose={() => setDialog(null)}
          onConfirm={startHandoff}
        />
      )}
      {overview.dialogs}
      {bot && botActions && (
        <BotSettingsModal
          open={compactorOpen}
          bot={bot}
          models={models}
          api={api}
          botId={bot.id}
          projectId={bot.project_id}
          initialTab={botSettingsTab}
          onSchedulesChanged={handleSchedulesChanged}
          saving={savingCompactor}
          error={compactorError}
          onClose={() => {
            if (!savingCompactor) {
              setCompactorError(null);
              setCompactorOpen(false);
              setSchedulesRefreshKey((k) => k + 1);
            }
          }}
          onSave={async (patch) => {
            setSavingCompactor(true);
            setCompactorError(null);
            try {
              await botActions.onUpdateBot(bot.id, patch);
              setCompactorOpen(false);
            } catch (err) {
              setCompactorError(err instanceof Error ? err.message : 'Failed to save bot settings');
            } finally {
              setSavingCompactor(false);
            }
          }}
          onDelete={() => botActions.onDeleteBot(bot.id)}
        />
      )}
    </div>
    </SessionImageFetcherContext.Provider>
    </AttachmentFetcherContext.Provider>
  );
}
