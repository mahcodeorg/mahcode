// Turns a draft into a real session on the daemon (first message time).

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
  if (choices.model && record.selected_model !== choices.model) {
    record = await api.updateSession(record.id, { selected_model: choices.model }).catch(() => record);
  }
  if (choices.permissionMode) {
    record = await updateSessionPermission(api, record.id, { permission_mode: choices.permissionMode }).catch(() => record);
  }
  return record;
}
