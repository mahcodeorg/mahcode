import { WifiOff } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import type { ApiClient } from '../../api/http';
import type { ModelInfo, SessionRecord } from '../../api/types';
import type { ConnectionState, MahcodeSocket } from '../../api/ws';
import { useSession } from '../../session/useSession';
import { browserStore, loadLastModel, saveLastModel, type ServerConfig } from '../../store/servers';
import { Composer } from './Composer';
import { ModelPicker } from './ModelPicker';
import { PermissionPrompt, QuestionPrompt } from './Prompts';
import { SessionHeader } from './SessionHeader';
import { Transcript } from './Transcript';

function pickDefaultModel(record: SessionRecord | null, models: ModelInfo[], serverId: string): string | null {
  const available = (id: string | null | undefined) => (id && (models.length === 0 || models.some((m) => m.id === id)) ? id : null);
  return (
    available(record?.selected_model) ??
    available(loadLastModel(browserStore(), serverId)) ??
    models.find((m) => m.isActive)?.id ??
    models[0]?.id ??
    null
  );
}

export function SessionView({
  api,
  socket,
  server,
  sessionId,
  record,
  models,
  connection,
  onOpenMenu,
  onExpandSidebar,
  onSessionChanged,
}: {
  api: ApiClient;
  socket: MahcodeSocket;
  server: ServerConfig;
  sessionId: string;
  record: SessionRecord | null;
  models: ModelInfo[];
  connection: ConnectionState;
  onOpenMenu: () => void;
  onExpandSidebar?: () => void;
  onSessionChanged: (session: SessionRecord) => void;
}) {
  const session = useSession(api, socket, sessionId);
  const { state } = session;
  const [model, setModel] = useState<string | null>(() => pickDefaultModel(record, models, server.id));
  const [userPicked, setUserPicked] = useState(false);

  // Late-arriving session record / model catalog can refine the default.
  useEffect(() => {
    if (userPicked) return;
    const next = pickDefaultModel(record, models, server.id);
    if (next) setModel(next);
  }, [record, models, server.id, userPicked]);

  const changeModel = useCallback(
    (id: string) => {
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

  const isChild = !!record?.parent_session_id;
  const title = state.title ?? record?.title ?? 'Session';
  const activeSubagents = Object.values(state.subagents).filter((s) => s.status === 'running').length;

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
    <div className="flex min-h-0 flex-1 flex-col">
      <SessionHeader
        title={title}
        running={state.running}
        turnStartedAt={state.turnStartedAt}
        usage={state.usage}
        lastInputTokens={state.lastInputTokens}
        activeSubagents={activeSubagents}
        models={models}
        model={model}
        onModelChange={changeModel}
        onStop={session.cancel}
        onOpenMenu={onOpenMenu}
        onExpandSidebar={onExpandSidebar}
      />
      {connection !== 'open' && (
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
      <Transcript
        items={state.items}
        running={state.running}
        retry={state.retry}
        loaded={state.loaded}
        footer={hasPrompts ? prompts : undefined}
      />
      {isChild ? (
        <p className="pb-safe border-t border-border px-4 py-3 text-center text-xs text-muted">
          Subagent sessions are view-only. Send input from the parent session.
        </p>
      ) : (
        <Composer
          key={sessionId}
          draftKey={`mahcode.draft.${server.id}.${sessionId}`}
          running={state.running}
          disabled={connection !== 'open'}
          placeholder={connection !== 'open' ? 'Waiting for connection…' : undefined}
          onSend={(text) => session.send(text, model)}
          onStop={session.cancel}
          toolbar={<ModelPicker models={models} value={model} onChange={changeModel} placement="up" />}
        />
      )}
    </div>
  );
}
