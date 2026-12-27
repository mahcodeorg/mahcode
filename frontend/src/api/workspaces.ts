// TypeScript contract for E0a: host identity (§3.1), project additions (§3.2),
// workspaces (§3.3, §4.1), session additions (§3.4), multi-session watch (§4.4)
// and moving sessions between workspaces (§4.5).
// Pure types, constants, and route path builders (no fetch code).

import type { SessionStatus, Timestamp, Uuid } from './types';

// ---------------------------------------------------------------------------
// §3.1 Host
// ---------------------------------------------------------------------------

export type HostPlatform = 'linux' | 'macos' | 'windows';

/** `GET /api/host` */
export interface HostInfo {
  /** Stable daemon id, generated once and stored in `app_preferences`. */
  id: string;
  hostname: string;
  platform: HostPlatform;
  /** Daemon version (same string as `/api/health`). */
  version: string;
  /** `true` when this request arrived over loopback → label "Local <Platform>". */
  is_local_request: boolean;
}

// ---------------------------------------------------------------------------
// §3.2 Project additions (optional fields on `ProjectRecord`)
// ---------------------------------------------------------------------------

export type ProjectIcon =
  | { type: 'lucide'; name: string }
  | { type: 'emoji'; value: string }
  | { type: 'letters'; value: string };

/** Fields added to `ProjectRecord`; all absent on older daemons. */
export interface ProjectWorkspaceFields {
  /** `null` → default Folder icon. */
  icon?: ProjectIcon | null;
  sort_order?: number | null;
  /** Default base for new workspaces; `null` → detect `origin/HEAD`. */
  base_ref?: string | null;
  /** Shell run in every new workspace (overrides `.mahcode/workspace.toml`). */
  setup_script?: string | null;
  /** Hidden from the sidebar without deleting. */
  hidden_at?: Timestamp | null;
  /** `false` for non-git projects (single primary workspace, no git features). */
  is_git?: boolean;
}

/** `PATCH /api/projects/{id}`; `null` clears a field. */
export interface UpdateProjectRequest {
  name?: string;
  icon?: ProjectIcon | null;
  sort_order?: number | null;
  base_ref?: string | null;
  setup_script?: string | null;
  hidden?: boolean;
}

// ---------------------------------------------------------------------------
// §3.3 / §4.1 Workspaces
// ---------------------------------------------------------------------------

export type WorkspaceId = Uuid;
export type WorkspaceKind = 'primary' | 'managed' | 'external';
export type WorkspaceSetupState = 'none' | 'running' | 'ok' | 'failed';

/** Live git summary; `null` on `WorkspaceRecord.git` for non-git projects. */
export interface WorkspaceGitSummary {
  /** Current branch, `null` when HEAD is detached. */
  branch: string | null;
  /** Commits ahead/behind the upstream (0 when there is no upstream). */
  ahead: number;
  behind: number;
  /** Count of changed paths (staged + unstaged + untracked). */
  dirty_files: number;
  /** Lines added/removed across the working tree vs HEAD (sidebar `+N/−M`). */
  insertions: number;
  deletions: number;
}

/**
 * `GET /api/workspaces/{id}` and list elements. Table row (§3.3) + live git
 * summary. The UI rollup state is **not** sent: clients compute it from the
 * sessions whose `workspace_id` matches (`frontend/src/workspace/status.ts`).
 */
export interface WorkspaceRecord {
  id: WorkspaceId;
  project_id: string;
  /** Absolute checkout path on the host. */
  path: string;
  kind: WorkspaceKind;
  /** Short slug, unique per project (e.g. `eu-promo-checkout`). */
  name: string;
  /** User title; `null` → show `name`. */
  display_name: string | null;
  /** Branch the workspace was created from (`null` for primary/external). */
  base_ref: string | null;
  /** Lineage for worker workspaces (§4.8). */
  parent_workspace_id: WorkspaceId | null;
  created_by_session_id: Uuid | null;
  /** One-line card note; empty string when unset. */
  note: string;
  setup_state: WorkspaceSetupState;
  pinned_at: Timestamp | null;
  archived_at: Timestamp | null;
  sort_order: number | null;
  last_activity_at: Timestamp;
  created_at: Timestamp;
  git: WorkspaceGitSummary | null;
}

/** Query for `GET /api/projects/{id}/workspaces`. */
export interface ListWorkspacesQuery {
  include_external?: boolean;
  include_archived?: boolean;
}

/** `POST /api/projects/{id}/workspaces` */
export interface CreateWorkspaceRequest {
  /** Slug; omitted → generated `<adjective>-<noun>`. */
  name?: string;
  /** Omitted → `mahcode/<name>`. */
  branch?: string;
  /** Omitted → project `base_ref` → `origin/HEAD` → current branch. */
  base_ref?: string;
  /** Check out an existing `branch` instead of creating one. */
  existing_branch?: boolean;
  note?: string;
  parent_workspace_id?: WorkspaceId;
  start_session?: { model?: string; prompt?: string };
}

/**
 * `POST /api/projects/{id}/workspaces` → HTTP 202. The row exists right away
 * with `setup_state` `running` or `none`; progress arrives as
 * `workspace_updated` events.
 */
export interface CreateWorkspaceResponse {
  workspace: WorkspaceRecord;
  /** Present when `start_session` was given. */
  session_id?: Uuid;
}

/** `PATCH /api/workspaces/{id}`; `display_name: null` resets to `name`. */
export interface UpdateWorkspaceRequest {
  display_name?: string | null;
  note?: string;
  pinned?: boolean;
  archived?: boolean;
  sort_order?: number | null;
}

/** Query for `DELETE /api/workspaces/{id}` (managed workspaces only). */
export interface DeleteWorkspaceQuery {
  /** Remove a dirty worktree and delete an unmerged branch. */
  force?: boolean;
  /** Delete the sessions too; default detaches them to the primary workspace. */
  delete_sessions?: boolean;
}

/** `POST /api/workspaces/{id}/sessions` */
export interface CreateWorkspaceSessionRequest {
  model?: string;
  prompt?: string;
}

/** `POST /api/workspaces/{id}/sessions` response. */
export interface CreateWorkspaceSessionResponse {
  session_id: Uuid;
}

// ---------------------------------------------------------------------------
// §3.4 Session additions / §4.5 Move
// ---------------------------------------------------------------------------

/** Pending blocking request on a session (derived, not stored). */
export type SessionAttention = 'permission' | 'question';

/** Fields added to `SessionRecord`; all absent on older daemons. */
export interface SessionWorkspaceFields {
  workspace_id?: WorkspaceId | null;
  attention?: SessionAttention | null;
  last_read_at?: Timestamp | null;
  /** `status_changed_at > last_read_at` and status is idle/completed/faulted. */
  unread?: boolean;
  /**
   * Client-only, never sent by the server: true after an explicit "mark as
   * unread", false once read or once a newer turn finished.
   */
  marked_unread?: boolean;
}

/**
 * `PATCH /api/sessions/{id}` move payload. Same project only; refused with
 * 409 `session_running` while the session runs. Emits
 * `session_metadata_changed` carrying `workspace_id`.
 */
export interface MoveSessionRequest {
  workspace_id: WorkspaceId;
}

// ---------------------------------------------------------------------------
// §3.5 UI status vocabulary
// ---------------------------------------------------------------------------

export type SessionUiState = 'needs-you' | 'working' | 'failed' | 'done-unread' | 'done' | 'idle';

/** Highest priority first; rollup picks the first state present. */
export const SESSION_UI_STATE_PRIORITY: readonly SessionUiState[] = [
  'needs-you',
  'failed',
  'working',
  'done-unread',
  'done',
  'idle',
];

/** Statuses after which a session can be `unread`. */
export const UNREAD_ELIGIBLE_STATUSES: readonly SessionStatus[] = ['idle', 'completed', 'faulted'];

// ---------------------------------------------------------------------------
// Events (members of `SystemEvent`, broadcast to every client)
// ---------------------------------------------------------------------------

export type WorkspaceEvent =
  | { type: 'workspace_created'; workspace: WorkspaceRecord }
  /** Any row change: rename, note, pin, archive, setup_state, git summary. */
  | { type: 'workspace_updated'; workspace: WorkspaceRecord }
  | { type: 'workspace_deleted'; workspace_id: WorkspaceId; project_id: string }
  | { type: 'session_attention_changed'; session_id: Uuid; attention: SessionAttention | null }
  | {
      type: 'session_read_changed';
      session_id: Uuid;
      last_read_at: Timestamp | null;
      unread: boolean;
    };

// ---------------------------------------------------------------------------
// §4.4 Multi-session watch (WebSocket)
// ---------------------------------------------------------------------------

/** Max sessions one socket may watch; extra ids are dropped (first 8 kept). */
export const WATCH_MAX_SESSIONS = 8;
/** Client batches pane mount/unmount into one `watch` after this delay. */
export const WATCH_DEBOUNCE_MS = 50;

/**
 * Replaces the socket's watched set. `subscribe {session_id}` stays as an
 * alias for `watch {[session_id]}` (`null` → empty set).
 */
export interface WatchCommand {
  command: 'watch';
  session_ids: Uuid[];
}

/** Server reply with the accepted set (after de-duplication and the cap). */
export interface WatchingMessage {
  kind: 'watching';
  session_ids: Uuid[];
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/** Machine-readable error codes for E0a routes; body `{error, message?}`. */
export type WorkspaceErrorCode =
  | 'project_not_found' // HTTP 404
  | 'workspace_not_found' // HTTP 404
  | 'session_not_found' // HTTP 404
  | 'session_running' // HTTP 409 (move, or delete with running sessions)
  | 'workspace_name_taken' // HTTP 409
  | 'branch_exists' // HTTP 409 (create without `existing_branch`)
  | 'workspace_dirty' // HTTP 409 (delete without `force`)
  | 'not_git' // HTTP 412 (managed workspace requested on a non-git project)
  | 'git_not_installed' // HTTP 412 (git executable not installed)
  | 'not_a_git_repo' // HTTP 412 (folder is not inside a Git repository)
  | 'not_managed' // HTTP 422 (delete of primary/external)
  | 'project_mismatch' // HTTP 422 (move to another project's workspace)
  | 'invalid_name' // HTTP 422
  | 'invalid_branch' // HTTP 422
  | 'git_failed'; // HTTP 500 (`message` carries the stderr tail)

export interface WorkspaceErrorBody {
  error: WorkspaceErrorCode | (string & {});
  message?: string;
}

// ---------------------------------------------------------------------------
// Routes
// ---------------------------------------------------------------------------

function query(params: Record<string, boolean | undefined>): string {
  const search = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value !== undefined) search.set(key, String(value));
  }
  const qs = search.toString();
  return qs ? `?${qs}` : '';
}

const ws = (id: WorkspaceId): string => `/api/workspaces/${encodeURIComponent(id)}`;

/** Pure route path builders for E0a endpoints. */
export const workspaceRoutes = {
  host: (): string => '/api/host',
  project: (projectId: string): string => `/api/projects/${encodeURIComponent(projectId)}`,
  list: (projectId: string, q?: ListWorkspacesQuery): string =>
    `/api/projects/${encodeURIComponent(projectId)}/workspaces${query({ ...q })}`,
  create: (projectId: string): string =>
    `/api/projects/${encodeURIComponent(projectId)}/workspaces`,
  workspace: (id: WorkspaceId): string => ws(id),
  remove: (id: WorkspaceId, q?: DeleteWorkspaceQuery): string => `${ws(id)}${query({ ...q })}`,
  sessions: (id: WorkspaceId): string => `${ws(id)}/sessions`,
  /** `PATCH` with `MoveSessionRequest`. */
  session: (sessionId: Uuid): string => `/api/sessions/${encodeURIComponent(sessionId)}`,
  /** `POST` marks read; `DELETE` marks unread. Both emit `session_read_changed`. */
  sessionRead: (sessionId: Uuid): string => `/api/sessions/${encodeURIComponent(sessionId)}/read`,
} as const;
