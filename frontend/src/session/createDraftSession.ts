// Turns a draft into a real session on the daemon (first message time).

import { ApiError } from '../api/errors';
import type { ApiClient } from '../api/http';
import type { PermissionMode } from '../api/permissions';
import { updateSessionPermission } from '../api/permissionsHttp';
import type { SessionRecord } from '../api/types';
import { createWorkspaceSession } from '../api/workspacesHttp';
import type { SessionDraft } from './draftSession';
import { createSessionIn } from './newSession';

export interface DraftChoices {
  model: string | null;
  /** `null` inherits the daemon default. */
  permissionMode: PermissionMode | null;
}

/** The session exists, but its permission mode was not set: nothing may be sent to it yet. */
export class DraftPermissionModeError extends Error {
  constructor(
    readonly record: SessionRecord,
    /** `null` is a failed reset to the daemon default. */
    readonly mode: PermissionMode | null,
    cause: unknown,
  ) {
    const unsupported = cause instanceof ApiError && cause.code === 'unsupported_permission_mode';
    super(unsupported ? 'this model does not support it. Pick another mode or model.' : (cause as Error).message, { cause });
    this.name = 'DraftPermissionModeError';
  }
}

export async function createDraftSession(
  api: Pick<ApiClient, 'workspaceClient' | 'getSession' | 'createSession' | 'updateSession'>,
  draft: SessionDraft,
  choices: DraftChoices,
): Promise<SessionRecord> {
  let record: SessionRecord;
  if (draft.workspaceId) {
    const { session_id } = await createWorkspaceSession(api.workspaceClient(), draft.workspaceId, {
      ...(choices.model ? { model: choices.model } : {}),
    });
    record = await api.getSession(session_id);
  } else if (draft.projectId) {
    record = await createSessionIn(api, draft.projectId);
  } else {
    throw new Error('Draft has no project or workspace');
  }
  return applyDraftChoices(api, record, choices);
}

/**
 * Brings a created session in line with the draft's choices. `resetPermission`
 * sends an inherited (`null`) mode too, for a session that was asked for another one.
 */
export async function applyDraftChoices(
  api: Pick<ApiClient, 'updateSession'>,
  session: SessionRecord,
  choices: DraftChoices,
  resetPermission = false,
): Promise<SessionRecord> {
  let record = session;
  if (choices.model && record.selected_model !== choices.model) {
    record = await api.updateSession(record.id, { selected_model: choices.model }).catch(() => record);
  }
  if (choices.permissionMode || resetPermission) {
    try {
      record = await updateSessionPermission(api, record.id, { permission_mode: choices.permissionMode });
    } catch (error) {
      throw new DraftPermissionModeError(record, choices.permissionMode, error);
    }
  }
  return record;
}
