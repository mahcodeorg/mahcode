import type { ApiClient } from '../api/http';
import type { SessionRecord } from '../api/types';

/** Title the daemon replaces with an LLM-generated one after the first message. */
export const PLACEHOLDER_TITLE = 'Interactive Session';
export const DEFAULT_AGENT = 'Code';

export function createSessionIn(api: Pick<ApiClient, 'createSession'>, projectId: string): Promise<SessionRecord> {
  return api.createSession({ project_id: projectId, agent: DEFAULT_AGENT, title: PLACEHOLDER_TITLE });
}
