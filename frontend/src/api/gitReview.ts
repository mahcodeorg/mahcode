// TypeScript contract for §4.2 Git & review API (per workspace) + Review notes.
// Pure types, error codes, constants, and route path builders (no fetch code).

import type { Timestamp, Uuid } from './types';

/** Default maximum size of a unified diff returned by `GET .../git/diff` (512 KiB). */
export const GIT_DIFF_MAX_BYTES = 512 * 1024;

export type GitDiffScope = 'unstaged' | 'staged' | 'branch';

export interface GitStatusFile {
  /** Repo-relative path (forward slashes, no `..`, no leading `/`). */
  path: string;
  /** Index status code from `git status --porcelain=v2` (e.g. `'M'`, `'A'`, `'R'`, `'D'`, `'?'`, `' '`). */
  x: string;
  /** Worktree status code from `git status --porcelain=v2`. */
  y: string;
  /** Original repo-relative path when `x === 'R'` (renamed). */
  renamed_from?: string;
}

/** `GET /api/workspaces/{id}/git/status` */
export interface GitStatus {
  /** Current branch name, or `null` when HEAD is detached. */
  branch: string | null;
  ahead: number;
  behind: number;
  files: GitStatusFile[];
}

/** Query params for `GET /api/workspaces/{id}/git/diff`. */
export interface GitDiffQuery {
  /** Optional repo-relative file path; omit for full scope diff. */
  path?: string;
  scope?: GitDiffScope;
}

/** `GET /api/workspaces/{id}/git/diff` */
export interface GitDiffResponse {
  /** Unified diff text (truncated to `GIT_DIFF_MAX_BYTES` when oversized). */
  diff: string;
  /** `true` if `diff` was truncated at the server byte cap. */
  truncated: boolean;
}

/** `POST /api/workspaces/{id}/git/stage`, `/unstage`, `/discard` */
export interface GitPathsRequest {
  /** Repo-relative paths to operate on. */
  paths: string[];
}

/** `POST /api/workspaces/{id}/git/commit` */
export interface GitCommitRequest {
  message: string;
  amend?: boolean;
}

/** `POST /api/workspaces/{id}/git/commit` response. */
export interface GitCommitResponse {
  /** Short commit SHA (`git rev-parse --short HEAD`). */
  commit: string;
  status: GitStatus;
}

/** `POST /api/workspaces/{id}/git/commit-message` */
export interface GitCommitMessageResponse {
  message: string;
}

/** `POST /api/workspaces/{id}/git/push` */
export interface GitPushRequest {
  set_upstream: boolean;
}

export type PrState = 'OPEN' | 'CLOSED' | 'MERGED' | (string & {});

/** `GET /api/workspaces/{id}/git/pr` (returns `PrInfo | null`). */
export interface PrInfo {
  number: number;
  url: string;
  state: PrState;
  checks_summary: string;
}

export type PrInfoResponse = PrInfo | null;

/** `POST /api/workspaces/{id}/git/pr` */
export interface CreatePrRequest {
  title?: string;
  body?: string;
  base?: string;
  draft?: boolean;
}

/** `GET /api/workspaces/{id}/git/checks` element (`gh pr checks --json`). */
export interface PrCheck {
  name: string;
  state: string;
  conclusion: string | null;
  url: string | null;
}

/** `POST /api/workspaces/{id}/git/checks/fix` */
export interface FixChecksRequest {
  session_id?: Uuid;
}

/** `POST /api/workspaces/{id}/git/checks/fix` response. */
export interface FixChecksResponse {
  session_id: Uuid;
}

export type ReviewNoteScope = GitDiffScope;

/** Persisted review note row (`review_notes` table). */
export interface ReviewNote {
  id: string;
  workspace_id: string;
  /** Repo-relative path. */
  path: string;
  /** Inclusive start line for multi-line notes, or `null` for single-line notes. */
  start_line: number | null;
  /** Target line (end line for multi-line notes). */
  line: number;
  scope: ReviewNoteScope;
  body: string;
  sent_at: Timestamp | null;
  created_at: Timestamp;
}

/** `POST /api/workspaces/{id}/notes` */
export interface CreateReviewNoteRequest {
  path: string;
  start_line?: number | null;
  line: number;
  scope: ReviewNoteScope;
  body: string;
}

/** `PATCH /api/notes/{id}` (clears `sent_at` on the server). */
export interface UpdateReviewNoteRequest {
  body?: string;
  start_line?: number | null;
  line?: number;
}

/** `POST /api/workspaces/{id}/notes/send` */
export type SendReviewNotesRequest =
  | { session_id: Uuid; note_ids?: string[] }
  | { new_session: { model?: string }; note_ids?: string[] };

/** `POST /api/workspaces/{id}/notes/send` response. */
export interface SendReviewNotesResponse {
  session_id: Uuid;
  sent_count: number;
}

/** Machine-readable error codes returned by §4.2 git & review routes. */
export type GitReviewErrorCode =
  | 'workspace_not_found' // HTTP 404
  | 'note_not_found'      // HTTP 404
  | 'nothing_staged'      // HTTP 409
  | 'git_not_installed'   // HTTP 412 (git executable not found on PATH)
  | 'not_a_git_repo'      // HTTP 412 (folder is not inside a Git repository)
  | 'gh_missing'          // HTTP 412
  | 'gh_unauthenticated'  // HTTP 412
  | 'invalid_path'        // HTTP 422
  | 'invalid_branch'      // HTTP 422
  | 'invalid_message'     // HTTP 422
  | 'git_failed';         // HTTP 500 (git exited non-zero; `message` carries the stderr tail)

export interface GitReviewErrorBody {
  error: GitReviewErrorCode | (string & {});
  code?: GitReviewErrorCode | (string & {});
  message?: string;
}

function encodeWorkspace(workspaceId: string): string {
  return `/api/workspaces/${encodeURIComponent(workspaceId)}`;
}

/** Pure route path builders for §4.2 endpoints. */
export const gitReviewRoutes = {
  status: (workspaceId: string): string => `${encodeWorkspace(workspaceId)}/git/status`,
  diff: (workspaceId: string, query?: GitDiffQuery): string => {
    const base = `${encodeWorkspace(workspaceId)}/git/diff`;
    if (!query) return base;
    const params = new URLSearchParams();
    if (query.path !== undefined) params.set('path', query.path);
    if (query.scope !== undefined) params.set('scope', query.scope);
    const qs = params.toString();
    return qs ? `${base}?${qs}` : base;
  },
  stage: (workspaceId: string): string => `${encodeWorkspace(workspaceId)}/git/stage`,
  unstage: (workspaceId: string): string => `${encodeWorkspace(workspaceId)}/git/unstage`,
  discard: (workspaceId: string): string => `${encodeWorkspace(workspaceId)}/git/discard`,
  commit: (workspaceId: string): string => `${encodeWorkspace(workspaceId)}/git/commit`,
  commitMessage: (workspaceId: string): string => `${encodeWorkspace(workspaceId)}/git/commit-message`,
  push: (workspaceId: string): string => `${encodeWorkspace(workspaceId)}/git/push`,
  pr: (workspaceId: string): string => `${encodeWorkspace(workspaceId)}/git/pr`,
  checks: (workspaceId: string): string => `${encodeWorkspace(workspaceId)}/git/checks`,
  checksFix: (workspaceId: string): string => `${encodeWorkspace(workspaceId)}/git/checks/fix`,
  notes: (workspaceId: string): string => `${encodeWorkspace(workspaceId)}/notes`,
  note: (noteId: string): string => `/api/notes/${encodeURIComponent(noteId)}`,
  notesSend: (workspaceId: string): string => `${encodeWorkspace(workspaceId)}/notes/send`,
} as const;
