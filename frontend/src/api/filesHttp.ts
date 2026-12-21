// Typed HTTP helper for §4.6 workspace file search (`@` mentions).
// Pure wrapper over `WorkspaceHttpClient` so auth, throttling, timeouts,
// and relay transport stay in `ApiClient` / `Transport`.

import { filesRoutes } from './files';
import type { FileMatch, FileSearchQuery } from './files';
import type { WorkspaceHttpClient } from './workspacesHttp';

/** `GET /api/workspaces/{id}/files` */
export function searchWorkspaceFiles(
  client: WorkspaceHttpClient,
  workspaceId: string,
  query?: FileSearchQuery,
): Promise<FileMatch[]> {
  return client.request<FileMatch[]>('GET', filesRoutes.search(workspaceId, query));
}
