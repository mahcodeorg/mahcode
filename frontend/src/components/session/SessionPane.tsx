import { AlertTriangle } from 'lucide-react';
import { Suspense, lazy, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { CombineJobView } from '../../api/combine';
import type { ApiClient } from '../../api/http';
import { searchWorkspaceFiles } from '../../api/filesHttp';
import type { SessionPermissionInfo } from '../../api/permissions';
import { updateSessionPermission } from '../../api/permissionsHttp';
import { transportFor } from '../../api/transportFor';
import type { MigrationPreviewResponse, ModelInfo, SessionRecord } from '../../api/types';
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
import { addOutput, EMPTY_PROGRESS, type SummaryProgress } from '../../session/summaryProgress';
import { MigrationBanner } from './MigrationBanner';
import { ModelPicker } from './ModelPicker';
import { PermissionModePicker } from './PermissionModePicker';
import { PermissionPrompt, QuestionPrompt } from './Prompts';
import { automationEventOf } from '../../lib/automations/listState';
import { ReconnectBanner } from './ReconnectBanner';
import { SessionHeader, type AutomationLink, type OwnerSessionLink } from './SessionHeader';
import { SUMMARY_STEPS, SummaryProgressCard } from './SummaryProgressCard';
import { TelemetryChip } from './TelemetryChip';
import { TelemetryPanel, type TelemetryPanelData } from './TelemetryPanel';
import type { BotView } from '../../api/bots';
import type { BotOverviewActions } from './overview/BotOverview';
import { BotSettingsModal, type BotSettingsTab } from './overview/BotSettingsModal';
import { isPersonalBot } from '../../api/bots';
import { isLocked, lockedBotDisabledReason, lockedBotModelWarning } from '../bots/permissionState';
import { useSessionOverview } from './overview/SessionOverview';
import { useSubagentOverlays } from './SubagentOverlay';
import { ProcessLinkContext, type ProcessLinks } from './processes/parts';
import { AttachedSessionsContext } from './tools/attachedSession';
import { OpenChildContext, type ChildRef } from './tools/subagent';

const TerminalOverlay = lazy(() => import('../terminal/TerminalOverlay').then((m) => ({ default: m.TerminalOverlay })));
const ProcessLogViewer = lazy(() => import('./processes/ProcessLogViewer').then((m) => ({ default: m.ProcessLogViewer })));
import { Transcript } from './Transcript';
import { PrivateChatView } from './private/PrivateChatView';
import { usePrivateChat } from './private/usePrivateChat';
import { WaitingOnSessionsBanner, runningManagedSessions } from './WaitingOnSessionsBanner';
import { findModelInfo, modelNeedsPersist } from '../../lib/models';
import { useSlashCommands, type WorkspaceCommandActions } from './useSlashCommands';
import { useTelemetryPanel } from './useTelemetryPanel';
import { useQuota } from '../../session/useQuota';
import { useCharacter3d } from '../avatar3d/useCharacter3d';
import { DESKTOP_QUERY, useMediaQuery } from '../../workspace/useMediaQuery';

type Dialog = 'help' | 'rename' | 'delete' | 'handoff' | null;

/** A handoff this client started: the run lives in the session's progress card. */
interface HandoffRun {
  /** Model writing the summary. */
  model: string;
  /** Whether the current session is replaced instead of a new one created. */
  overrideCurrent: boolean;
  /** The summary is written and the session is being created or replaced. */
  finishing: boolean;
  /** When the run started (ms since epoch). */
  startedAt: number;
  /** Stage of the summary being written. */
  progress: SummaryProgress;
  /** Failure message, when the run failed. */
  error: string | null;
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
  const isPrivate = usePrivateChat({ api, socket, sessionId, bot, record, reload: session.reload, onSessionChanged });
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
  const [composerInsert, setComposerInsert] = useState<{ seq: number; text: string } | null>(null);
  useEffect(() => setComposerInsert(null), [sessionId]);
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
  // A compaction does not lock the chat: messages wait for it in the daemon.
  const isBusy = isCombining || isMigrating || isHandingOff;
  const lockedPersonalBot = Boolean(bot && isPersonalBot(bot) && isLocked(bot.permissions ?? {}));
  const disabledModelReason = lockedPersonalBot ? lockedBotDisabledReason : undefined;
  const lockedModelWarning = lockedPersonalBot ? lockedBotModelWarning(model, 'settings') : null;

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
  // Schedules also change on the daemon: a one-time one is removed after it runs.
  useEffect(
    () =>
      socket.onMessage((message) => {
        if (automationEventOf(message)) handleSchedulesChanged();
      }),
    [socket, handleSchedulesChanged],
  );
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
  const desktop = useMediaQuery(DESKTOP_QUERY);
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
    compactingSince,
    compactionProgress: state.summaryProgress,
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


  const lastItem = state.items[state.items.length - 1];
  const character3d = useCharacter3d({
    api,
    serverId: server.id,
    bot,
    running: state.running,
    compacting: isCompacting,
    asking: state.permissions.length > 0 || state.question !== null,
    waitingOn: runningManaged.length,
    streamed: lastItem?.kind === 'assistant' && lastItem.streaming ? lastItem.content.length : 0,
    inset: overview.inset,
    transcriptRef: columnRef,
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
      if (lockedModelWarning) return false;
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
    [api, sessionId, model, deliverMessage, lockedModelWarning],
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
        finishing: false,
        startedAt: Date.now(),
        progress: EMPTY_PROGRESS,
        error: null,
      });
      void (commands ?? noop)
        .handoff(selected, overrideCurrent, (event) => {
          const update = (change: (run: HandoffRun) => Partial<HandoffRun>) =>
            setHandoffRun((prev) => (prev ? { ...prev, ...change(prev) } : prev));
          if (event.type === 'status') {
            if (event.stage === 'streaming') update((run) => ({ model: event.model ?? run.model }));
            else update(() => ({ finishing: true }));
          } else if (event.type === 'thinking' || event.type === 'delta') {
            update((run) => ({ progress: addOutput(run.progress, event.delta, event.type === 'thinking') }));
          } else if (event.type === 'queued') {
            update((run) => ({ progress: { ...run.progress, queued: event.waiting } }));
          } else if (event.type === 'retry') {
            update((run) => ({ progress: { ...(event.discard ? EMPTY_PROGRESS : run.progress), retry: event } }));
          }
        })
        .then(() => {
          if (handoffSeqRef.current === runId) setHandoffRun(null);
        })
        .catch((error: Error) => {
          if (handoffSeqRef.current !== runId) return;
          setHandoffRun((prev) =>
            prev ? { ...prev, error: error.message || 'Handoff failed' } : prev,
          );
        });
    },
    [commands, noop],
  );

  const { removeWaiting } = session;
  const editWaiting = useCallback(
    (messageId: string, text: string) => {
      if (removeWaiting(messageId)) setComposerInsert((prev) => ({ seq: (prev?.seq ?? 0) + 1, text }));
    },
    [removeWaiting],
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
    const replacing = run ? run.overrideCurrent : Boolean(state.handoff?.override_current);
    const headline = replacing ? 'Replacing this session with a handoff summary' : 'Handing off to a new session';
    const modelLabel = run?.model ?? state.handoff?.model;
    // Only the client that started the run hears that the summary is done.
    const steps = run
      ? [...SUMMARY_STEPS, { stage: 'finishing' as const, label: replacing ? 'Replace' : 'Create' }]
      : SUMMARY_STEPS;
    return (
      <SummaryProgressCard
        testId="handoff-progress-card"
        headline={headline}
        labels={{ finishing: replacing ? 'Replacing the current session' : 'Creating the new session' }}
        steps={steps}
        finishing={run?.finishing}
        hint={modelLabel ? `Summarizing with ${modelLabel}` : undefined}
        startedAt={run?.startedAt ?? state.handoffSince ?? undefined}
        progress={run ? run.progress : state.summaryProgress}
        error={run?.error ?? null}
        footnote="The chat is locked until the handoff finishes."
        onDismiss={() => setHandoffRun(null)}
      />
    );
  }, [handoffRun, state.handoff, state.handoffSince, state.summaryProgress]);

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
        asking={state.permissions.length > 0 || state.question !== null || Boolean(bot?.attention)}
        bot={bot}
        onOpenOverview={overview.openPopover}
        overview={overview.headerButton}
        telemetry={
          <TelemetryChip
            ref={chipRef}
            view={view}
            watchdog={live.watchdog}
            compacting={isCompacting}
            open={panel.open || panel.docked}
            compact={!desktop}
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
      ) : (
        <ReconnectBanner connection={connection} onRetry={() => socket.reconnectNow()} />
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
      <div className="relative flex min-w-0 flex-1 flex-col">
      <div ref={columnRef} className="relative flex min-h-0 flex-1 flex-col">
        {isPrivate ? (
          <PrivateChatView
            status={record?.status}
            running={state.running}
            compacting={isCompacting}
            onStop={session.cancel}
            onOpenSettings={bot && botActions ? () => openBotSettings('general') : undefined}
          >
            {!isChild && (
              <ModelPicker models={models} value={model} onChange={changeModel} placement="up" open={pickerOpen} onOpenChange={setPickerOpen} disabled={isBusy || isCompacting} disabledModelReason={disabledModelReason} />
            )}
          </PrivateChatView>
        ) : (
        <AttachedSessionsContext.Provider value={attachedHost}>
        <OpenChildContext.Provider value={openFromMain}>
          <ProcessLinkContext.Provider value={processLinks}>
          <Transcript
            sessionId={sessionId}
            sessionStore={session.store}
            items={state.items}
            waiting={state.waiting}
            onForceSend={session.forceSend}
            compacting={isCompacting}
            compactingSince={compactingSince}
            onRemoveWaiting={isChild ? undefined : session.removeWaiting}
            onEditWaiting={isChild ? undefined : editWaiting}
            running={state.running}
            retry={state.retry}
            loaded={state.loaded}
            footer={hasPrompts ? prompts : undefined}
            insetRight={overview.inset + character3d.reserve}
            activity={
              processes.list.length > 0
                ? { ...state, compacting: isCompacting, processes: processes.list }
                : { ...state, compacting: isCompacting }
            }
            hasMoreHistory={state.hasMoreHistory}
            loadingOlder={session.loadingOlder}
            onLoadMore={session.loadOlderHistory}
            onTrimToLatest={session.trimHistory}
            onContinue={record?.status === 'faulted' && !lockedModelWarning ? () => void sendMessage('continue', []) : undefined}
            onScrollbarWidth={setScrollbarWidth}
            onOpenSession={onSelectSession ? showAttachedSession : undefined}
            bot={bot}
            model={model}
            onOpenCompactorSettings={bot && botActions ? () => openBotSettings('compaction') : undefined}
          />
          </ProcessLinkContext.Provider>
        </OpenChildContext.Provider>
        </AttachedSessionsContext.Provider>
        )}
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
      {isPrivate ? null : isChild ? (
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
            summaryProgress={state.summaryProgress}
            startedAt={state.migrationSince}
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
          {lockedModelWarning && (
            <div className="px-4 pt-2 sm:px-8">
              <div
                role="alert"
                data-testid="locked-bot-model-warning"
                className="mx-auto flex w-full max-w-[46rem] items-center gap-2 rounded-lg border border-warn/40 bg-warn/10 px-3 py-2 text-xs text-fg"
              >
                <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-warn" aria-hidden />
                <span className="min-w-0 flex-1">{lockedModelWarning}</span>
                {bot && botActions && (
                  <button
                    type="button"
                    onClick={() => openBotSettings('permissions')}
                    className="shrink-0 rounded-md px-2 py-0.5 text-[11px] font-medium text-warn underline-offset-2 hover:bg-warn/15 hover:underline"
                  >
                    Settings
                  </button>
                )}
              </div>
            </div>
          )}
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
                sendDisabled={Boolean(lockedModelWarning)}
                placeholder={
                  isCombining
                    ? 'Combining sessions… chat is locked until it finishes or is cancelled'
                    : isHandingOff
                      ? 'Handing off… chat is locked until it finishes'
                      : isMigrating
                        ? 'Migrating session… chat is locked until it finishes'
                        : connection !== 'open'
                          ? 'Waiting for connection…'
                          : isCompacting
                            ? 'Message sends after compaction'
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
                insert={composerInsert}
                sendLabel={isCompacting ? 'Send' : undefined}
                permissionPicker={
                  // A personal bot's switches replace the permission mode.
                  bot && isPersonalBot(bot) ? undefined : <PermissionModePicker
                    value={permissionInfo?.permission_mode}
                    effectiveMode={permissionInfo?.effective_permission_mode}
                    permissionModes={permissionInfo?.permission_modes}
                    disabled={connection !== 'open' || isBusy || isCompacting}
                    onChange={(mode) => {
                      void updateSessionPermission(api, sessionId, { permission_mode: mode })
                        .then(onSessionChanged)
                        .catch(() => undefined);
                    }}
                  />
                }
                lowPriorityToolbar={
                  <div className="flex items-center gap-1.5">
                    {bot && isPersonalBot(bot) ? null : (
                      <BranchPicker
                        api={api}
                        sessionId={sessionId}
                        disabled={connection !== 'open' || isBusy || isCompacting}
                        running={state.running}
                        workingDir={record?.working_dir}
                        onSessionChanged={onSessionChanged}
                        onSelectSession={onSelectSession}
                      />
                    )}
                  </div>
                }
                leftToolbar={
                  <ModelPicker models={models} value={model} onChange={changeModel} placement="up" open={pickerOpen} onOpenChange={setPickerOpen} disabled={isBusy || isCompacting} disabledModelReason={disabledModelReason} className="min-w-0 shrink" />
                }
              />
            );
          })()}
          {/* --- /E6-W1 --- */}
        </>
      )}
      </div>
      {character3d.layer}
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
          socket={socket}
          botId={bot.id}
          projectId={bot.project_id}
          initialTab={botSettingsTab}
          onSchedulesChanged={handleSchedulesChanged}
          schedulesRefreshKey={schedulesRefreshKey}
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
          onDelete={(deleteFolder) => botActions.onDeleteBot(bot.id, deleteFolder)}
        />
      )}
    </div>
    </SessionImageFetcherContext.Provider>
    </AttachmentFetcherContext.Provider>
  );
}
