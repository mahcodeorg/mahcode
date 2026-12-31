import { useCallback, useMemo, useRef, useState } from 'react';
import { ApiError } from '../../api/errors';
import type { ApiClient } from '../../api/http';
import { PERMISSION_MODE_LABELS, type PermissionMode } from '../../api/permissions';
import type { ModelInfo, SessionRecord } from '../../api/types';
import type { ConnectionState, MahcodeSocket } from '../../api/ws';
import type { Attachment } from '../../lib/attachments';
import { newId } from '../../lib/id';
import { applyDraftChoices, createDraftSession, DraftPermissionModeError } from '../../session/createDraftSession';
import { draftComposerKey, pickDefaultModel, type SessionDraft } from '../../session/draftSession';
import { composeWithAttachments } from '../../session/sendAttachments';
import { UploadCancelled } from '../../lib/uploadTracker';
import { browserStore, saveLastModel, type ServerConfig } from '../../store/servers';
import { toast } from '../ui/Toast';
import { Composer } from './Composer';
import { ModelPicker } from './ModelPicker';
import { PermissionModePicker } from './PermissionModePicker';
import { ReconnectBanner } from './ReconnectBanner';
import { SessionEmptyState } from './SessionEmptyState';
import { SessionHeader } from './SessionHeader';

const ALL_MODES: PermissionMode[] = ['ask', 'accept-edits', 'full-access'];

/**
 * A new session before its first message. Nothing exists on the daemon yet:
 * the session is created (with the chosen model and permission mode) when the
 * first message is sent, which is then delivered to it.
 */
export function DraftSessionPane({
  api,
  socket,
  server,
  draft,
  label,
  projectPath,
  models,
  connection,
  onOpenMenu,
  onExpandSidebar,
  onCreated,
  hideHeader = false,
}: {
  api: ApiClient;
  socket: MahcodeSocket;
  server: ServerConfig;
  draft: SessionDraft;
  /** Workspace or project name shown under the title. */
  label: string | null;
  projectPath: string | null;
  models: ModelInfo[];
  connection: ConnectionState;
  onOpenMenu: () => void;
  onExpandSidebar?: () => void;
  /** The session now exists and carries the first message; open it. */
  onCreated: (session: SessionRecord) => void;
  /** Desktop tab layout: the draft tab in the strip replaces the header. */
  hideHeader?: boolean;
}) {
  const [model, setModel] = useState<string | null>(() => draft.model ?? pickDefaultModel(null, models, server.id));
  const [userPicked, setUserPicked] = useState(false);
  const [permissionMode, setPermissionMode] = useState<PermissionMode | null>(null);
  const [pickerOpen, setPickerOpen] = useState(false);
  // A failed send keeps the session it created so a retry does not create another.
  const created = useRef<{ record: SessionRecord; permissionRequested: boolean } | null>(null);

  // The catalog can arrive after mount: follow it until the user picks a model.
  const effectiveModel = userPicked ? model : (model ?? pickDefaultModel(null, models, server.id));
  const changeModel = useCallback(
    (id: string) => {
      setModel(id);
      setUserPicked(true);
      saveLastModel(browserStore(), server.id, id);
    },
    [server.id],
  );

  const send = useCallback(
    async (text: string, attachments: Attachment[]): Promise<boolean> => {
      const previous = created.current;
      const choices = { model: effectiveModel, permissionMode };
      const permissionRequested = (previous?.permissionRequested ?? false) || permissionMode !== null;
      try {
        const record = previous
          ? await applyDraftChoices(api, previous.record, choices, previous.permissionRequested)
          : await createDraftSession(api, draft, choices);
        created.current = { record, permissionRequested };
        const content =
          attachments.length > 0 ? await composeWithAttachments(api, record.id, text, attachments) : text;
        const sent = socket.send({
          command: 'send_message',
          session_id: record.id,
          content,
          message_id: newId(),
          model: effectiveModel,
        });
        if (!sent) {
          toast('Not connected: could not send the message', 'error');
          return false;
        }
        onCreated(record);
        return true;
      } catch (error) {
        if (error instanceof DraftPermissionModeError) {
          // A deleted session cannot be retried: the next send creates a new one.
          const gone = error.cause instanceof ApiError && error.cause.status === 404;
          created.current = gone ? null : { record: error.record, permissionRequested };
          const name = error.mode ? PERMISSION_MODE_LABELS[error.mode] : 'Default';
          toast(`Could not set the permission mode to "${name}", so the message was not sent: ${error.message}`, 'error', 8000);
          return false;
        }
        if (!(error instanceof UploadCancelled)) toast(`Could not start the session: ${(error as Error).message}`, 'error');
        return false;
      }
    },
    [api, socket, draft, effectiveModel, permissionMode, onCreated],
  );

  const key = useMemo(() => draftComposerKey(server.id, draft), [server.id, draft]);
  const offline = connection !== 'open';

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {!hideHeader && <SessionHeader
        title="New session"
        running={false}
        turnStartedAt={null}
        activeSubagents={0}
        model={effectiveModel}
        projectPath={projectPath}
        serverName={server.name}
        connection={connection}
        onStop={() => undefined}
        onOpenMenu={onOpenMenu}
        onExpandSidebar={onExpandSidebar}
      />}
      <ReconnectBanner connection={connection} onRetry={() => socket.reconnectNow()} />
      <div className="scroll-thin flex min-h-0 flex-1 flex-col overflow-y-auto px-4 py-6 sm:px-8">
        <div className="flex min-h-full flex-col justify-center">
          <div className="mx-auto w-full max-w-[46rem]">
            <SessionEmptyState
              title={label ? `New session in ${label}` : 'New session'}
              emptyText="It is created when you send the first message."
            />
          </div>
        </div>
      </div>
      <Composer
        key={key}
        draftKey={key}
        running={false}
        disabled={offline}
        placeholder={offline ? 'Waiting for connection…' : undefined}
        onSend={send}
        onStop={() => undefined}
        permissionPicker={
          <PermissionModePicker
            value={permissionMode}
            permissionModes={ALL_MODES}
            disabled={offline}
            onChange={setPermissionMode}
          />
        }
        leftToolbar={
          <ModelPicker
            models={models}
            value={effectiveModel}
            onChange={changeModel}
            placement="up"
            open={pickerOpen}
            onOpenChange={setPickerOpen}
            className="min-w-0 shrink"
          />
        }
      />
    </div>
  );
}
