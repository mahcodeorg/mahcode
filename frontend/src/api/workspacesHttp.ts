// Typed HTTP helpers for E0a host, workspace, session-read, UI state, and layout endpoints.
// Pure wrappers over a thin `WorkspaceHttpClient` so auth, throttling, timeouts,
// and relay transport stay in `ApiClient` / `Transport`.

import { uiStateRoutes } from './uiState';
import type {
  LayoutDocument,
  PutLayoutRequest,
  PutUiStateRequest,
  UiStateDocument,
} from './uiState';
import type { Uuid } from './types';
import { workspaceRoutes } from './workspaces';
import type {
  CreateWorkspaceRequest,
  CreateWorkspaceResponse,
  CreateWorkspaceSessionRequest,
  CreateWorkspaceSessionResponse,
  DeleteWorkspaceQuery,
  HostInfo,
  ListWorkspacesQuery,
  UpdateWorkspaceRequest,
  WorkspaceId,
  WorkspaceRecord,
} from './workspaces';

export type HttpMethod = 'GET' | 'POST' | 'PATCH' | 'PUT' | 'DELETE';

/**
 * For requests that wait on a utility model: the daemon retries a failing
 * provider for minutes before it answers.
 */
export const MODEL_ACTION_TIMEOUT_MS = 20 * 60_000;

export interface WorkspaceHttpClient {
  request<T>(method: HttpMethod, path: string, body?: unknown, timeoutMs?: number): Promise<T>;
}

/** `GET /api/host` */
export function getHost(client: WorkspaceHttpClient): Promise<HostInfo> {
  return client.request<HostInfo>('GET', workspaceRoutes.host());
}

/** `GET /api/projects/{id}/workspaces` */
export function listWorkspaces(
  client: WorkspaceHttpClient,
  projectId: string,
  query?: ListWorkspacesQuery,
): Promise<WorkspaceRecord[]> {
  return client.request<WorkspaceRecord[]>('GET', workspaceRoutes.list(projectId, query));
}

/** `GET /api/workspaces/{id}` */
export function getWorkspace(
  client: WorkspaceHttpClient,
  workspaceId: WorkspaceId,
): Promise<WorkspaceRecord> {
  return client.request<WorkspaceRecord>('GET', workspaceRoutes.workspace(workspaceId));
}

/** `POST /api/projects/{id}/workspaces` (HTTP 202) */
export function createWorkspace(
  client: WorkspaceHttpClient,
  projectId: string,
  body: CreateWorkspaceRequest,
): Promise<CreateWorkspaceResponse> {
  return client.request<CreateWorkspaceResponse>('POST', workspaceRoutes.create(projectId), body);
}

/** `PATCH /api/workspaces/{id}` */
export function updateWorkspace(
  client: WorkspaceHttpClient,
  workspaceId: WorkspaceId,
  body: UpdateWorkspaceRequest,
): Promise<WorkspaceRecord> {
  return client.request<WorkspaceRecord>('PATCH', workspaceRoutes.workspace(workspaceId), body);
}

/** `DELETE /api/workspaces/{id}` (managed workspaces only) */
export function deleteWorkspace(
  client: WorkspaceHttpClient,
  workspaceId: WorkspaceId,
  query?: DeleteWorkspaceQuery,
): Promise<void> {
  return client.request<void>('DELETE', workspaceRoutes.remove(workspaceId, query));
}

/** `POST /api/workspaces/{id}/sessions` */
export function createWorkspaceSession(
  client: WorkspaceHttpClient,
  workspaceId: WorkspaceId,
  body: CreateWorkspaceSessionRequest = {},
): Promise<CreateWorkspaceSessionResponse> {
  return client.request<CreateWorkspaceSessionResponse>(
    'POST',
    workspaceRoutes.sessions(workspaceId),
    body,
  );
}

/** `POST /api/sessions/{id}/read` */
export function markSessionRead(client: WorkspaceHttpClient, sessionId: Uuid): Promise<void> {
  return client.request<void>('POST', workspaceRoutes.sessionRead(sessionId));
}

/** `DELETE /api/sessions/{id}/read` */
export function markSessionUnread(client: WorkspaceHttpClient, sessionId: Uuid): Promise<void> {
  return client.request<void>('DELETE', workspaceRoutes.sessionRead(sessionId));
}

/** `GET /api/ui-state` */
export function getUiState(client: WorkspaceHttpClient): Promise<UiStateDocument> {
  return client.request<UiStateDocument>('GET', uiStateRoutes.uiState());
}

/** `PUT /api/ui-state` */
export function putUiState(
  client: WorkspaceHttpClient,
  body: PutUiStateRequest,
): Promise<UiStateDocument> {
  return client.request<UiStateDocument>('PUT', uiStateRoutes.uiState(), body);
}

/** `GET /api/workspaces/{id}/layout` */
export function getWorkspaceLayout(
  client: WorkspaceHttpClient,
  workspaceId: WorkspaceId,
): Promise<LayoutDocument> {
  return client.request<LayoutDocument>('GET', uiStateRoutes.layout(workspaceId));
}

/** `PUT /api/workspaces/{id}/layout` */
export function putWorkspaceLayout(
  client: WorkspaceHttpClient,
  workspaceId: WorkspaceId,
  body: PutLayoutRequest,
): Promise<LayoutDocument> {
  return client.request<LayoutDocument>('PUT', uiStateRoutes.layout(workspaceId), body);
}
