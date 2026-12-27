// Typed HTTP helpers and error mapping for §4.2 git & review routes.
// Supports both a `WorkspaceHttpClient` (from `workspacesHttp.ts`) and a
// standalone `fetch`-based client so callers and tests can use either.

import { ApiError } from './errors';
import { gitReviewRoutes } from './gitReview';
import type {
  CreatePrRequest,
  CreateReviewNoteRequest,
  FixChecksRequest,
  FixChecksResponse,
  GitCommitMessageResponse,
  GitCommitRequest,
  GitCommitResponse,
  GitDiffQuery,
  GitDiffResponse,
  GitPathsRequest,
  GitPushRequest,
  GitReviewErrorBody,
  GitStatus,
  PrCheck,
  PrInfo,
  PrInfoResponse,
  ReviewNote,
  SendReviewNotesRequest,
  SendReviewNotesResponse,
  UpdateReviewNoteRequest,
} from './gitReview';
import { MODEL_ACTION_TIMEOUT_MS } from './workspacesHttp';
import type { HttpMethod, WorkspaceHttpClient } from './workspacesHttp';

export class GitReviewError extends ApiError {
  constructor(
    message: string,
    status: number,
    code?: string,
    detail?: string,
  ) {
    super(message, status, code, detail);
    this.name = 'GitReviewError';
  }
}

/** Maps a §4.2 HTTP status + error code to a user-readable message. */
export function formatGitReviewError(
  status: number,
  code?: string,
  detail?: string,
): string {
  switch (code) {
    case 'workspace_not_found':
      return 'Workspace not found.';
    case 'note_not_found':
      return 'Review note not found.';
    case 'nothing_staged':
      return 'Nothing staged to commit.';
    case 'git_not_installed':
      return 'Git is not installed on this machine.';
    case 'not_a_git_repo':
      return 'This folder is not a Git repository.';
    case 'gh_missing':
      return 'GitHub CLI (gh) is not installed on the host.';
    case 'gh_unauthenticated':
      return 'GitHub CLI (gh) is not authenticated on the host.';
    case 'invalid_path':
      return detail ? `Invalid path: ${detail}` : 'Invalid file path.';
    case 'invalid_branch':
      return detail ? `Invalid branch: ${detail}` : 'Invalid branch.';
    case 'invalid_message':
      return detail ? `Invalid commit message: ${detail}` : 'Commit message cannot be empty.';
    case 'invalid_note':
      return detail ? `Invalid note: ${detail}` : 'Invalid review note.';
    case 'git_failed':
      return detail ? `Git failed: ${detail}` : 'Git command failed.';
    default:
      break;
  }
  if (status === 404) return detail || 'Resource not found.';
  if (status === 409) return detail || 'Action conflicts with current git state.';
  if (status === 412) return detail || 'Precondition failed.';
  if (status === 422) return detail || 'Invalid request.';
  if (status >= 500) return detail || 'Server git error.';
  return detail || code || `Request failed (${status})`;
}

/** Normalizes any thrown `ApiError` or generic error into a `GitReviewError`. */
export function toGitReviewError(err: unknown): GitReviewError {
  if (err instanceof GitReviewError) return err;
  if (err instanceof ApiError) {
    return new GitReviewError(
      formatGitReviewError(err.status, err.code, err.detail),
      err.status,
      err.code,
      err.detail,
    );
  }
  const message = err instanceof Error ? err.message : String(err);
  return new GitReviewError(message || 'Network error', 0);
}

export interface FetchClientOptions {
  baseUrl?: string;
  token?: string;
  fetchFn?: typeof fetch;
}

/** Creates a `WorkspaceHttpClient` backed by `fetch` with §4.2 error parsing. */
export function createGitReviewFetchClient(options: FetchClientOptions = {}): WorkspaceHttpClient {
  const baseUrl = (options.baseUrl ?? '').replace(/\/+$/, '');
  const fetchFn = options.fetchFn ?? globalThis.fetch;

  return {
    async request<T>(method: HttpMethod, path: string, body?: unknown): Promise<T> {
      const headers: Record<string, string> = { Accept: 'application/json' };
      if (body !== undefined) headers['Content-Type'] = 'application/json';
      if (options.token) headers.Authorization = `Bearer ${options.token}`;

      const response = await fetchFn(`${baseUrl}${path}`, {
        method,
        headers,
        body: body === undefined ? undefined : JSON.stringify(body),
      });

      if (!response.ok) {
        const text = await response.text().catch(() => '');
        let parsed: GitReviewErrorBody | undefined;
        try {
          parsed = text ? (JSON.parse(text) as GitReviewErrorBody) : undefined;
        } catch {
          parsed = undefined;
        }
        const code =
          typeof parsed?.code === 'string'
            ? parsed.code
            : typeof parsed?.error === 'string'
              ? parsed.error
              : undefined;
        const detail = typeof parsed?.message === 'string' ? parsed.message : undefined;
        throw new GitReviewError(
          formatGitReviewError(response.status, code, detail),
          response.status,
          code,
          detail,
        );
      }

      if (response.status === 204) return undefined as T;
      const text = await response.text().catch(() => '');
      return (text ? JSON.parse(text) : undefined) as T;
    },
  };
}

async function call<T>(
  client: WorkspaceHttpClient,
  method: HttpMethod,
  path: string,
  body?: unknown,
  timeoutMs?: number,
): Promise<T> {
  try {
    return await client.request<T>(method, path, body, timeoutMs);
  } catch (err) {
    throw toGitReviewError(err);
  }
}

/** `GET /api/workspaces/{id}/git/status` */
export function getGitStatus(client: WorkspaceHttpClient, workspaceId: string): Promise<GitStatus> {
  return call<GitStatus>(client, 'GET', gitReviewRoutes.status(workspaceId));
}

/** `GET /api/workspaces/{id}/git/diff` */
export function getGitDiff(
  client: WorkspaceHttpClient,
  workspaceId: string,
  query?: GitDiffQuery,
): Promise<GitDiffResponse> {
  return call<GitDiffResponse>(client, 'GET', gitReviewRoutes.diff(workspaceId, query));
}

/** `POST /api/workspaces/{id}/git/stage` */
export function stageGitPaths(
  client: WorkspaceHttpClient,
  workspaceId: string,
  body: GitPathsRequest,
): Promise<GitStatus> {
  return call<GitStatus>(client, 'POST', gitReviewRoutes.stage(workspaceId), body);
}

/** `POST /api/workspaces/{id}/git/unstage` */
export function unstageGitPaths(
  client: WorkspaceHttpClient,
  workspaceId: string,
  body: GitPathsRequest,
): Promise<GitStatus> {
  return call<GitStatus>(client, 'POST', gitReviewRoutes.unstage(workspaceId), body);
}

/** `POST /api/workspaces/{id}/git/discard` */
export function discardGitPaths(
  client: WorkspaceHttpClient,
  workspaceId: string,
  body: GitPathsRequest,
): Promise<GitStatus> {
  return call<GitStatus>(client, 'POST', gitReviewRoutes.discard(workspaceId), body);
}

/** `POST /api/workspaces/{id}/git/commit` */
export function commitGit(
  client: WorkspaceHttpClient,
  workspaceId: string,
  body: GitCommitRequest,
): Promise<GitCommitResponse> {
  return call<GitCommitResponse>(client, 'POST', gitReviewRoutes.commit(workspaceId), body);
}

/** `POST /api/workspaces/{id}/git/commit-message` */
export function draftCommitMessage(
  client: WorkspaceHttpClient,
  workspaceId: string,
): Promise<GitCommitMessageResponse> {
  return call<GitCommitMessageResponse>(client, 'POST', gitReviewRoutes.commitMessage(workspaceId), undefined, MODEL_ACTION_TIMEOUT_MS);
}

/** `POST /api/workspaces/{id}/git/push` */
export function pushGit(
  client: WorkspaceHttpClient,
  workspaceId: string,
  body: GitPushRequest,
): Promise<GitStatus> {
  return call<GitStatus>(client, 'POST', gitReviewRoutes.push(workspaceId), body);
}

/** `GET /api/workspaces/{id}/git/pr` */
export function getPrInfo(client: WorkspaceHttpClient, workspaceId: string): Promise<PrInfoResponse> {
  return call<PrInfoResponse>(client, 'GET', gitReviewRoutes.pr(workspaceId));
}

/** `POST /api/workspaces/{id}/git/pr` */
export function createPr(
  client: WorkspaceHttpClient,
  workspaceId: string,
  body: CreatePrRequest = {},
): Promise<PrInfo> {
  return call<PrInfo>(client, 'POST', gitReviewRoutes.pr(workspaceId), body, MODEL_ACTION_TIMEOUT_MS);
}

/** `GET /api/workspaces/{id}/git/checks` */
export function getPrChecks(client: WorkspaceHttpClient, workspaceId: string): Promise<PrCheck[]> {
  return call<PrCheck[]>(client, 'GET', gitReviewRoutes.checks(workspaceId));
}

/** `GET /api/workspaces/{id}/notes` */
export function listReviewNotes(
  client: WorkspaceHttpClient,
  workspaceId: string,
): Promise<ReviewNote[]> {
  return call<ReviewNote[]>(client, 'GET', gitReviewRoutes.notes(workspaceId));
}

/** `POST /api/workspaces/{id}/notes` */
export function createReviewNote(
  client: WorkspaceHttpClient,
  workspaceId: string,
  body: CreateReviewNoteRequest,
): Promise<ReviewNote> {
  return call<ReviewNote>(client, 'POST', gitReviewRoutes.notes(workspaceId), body);
}

/** `PATCH /api/notes/{id}` */
export function updateReviewNote(
  client: WorkspaceHttpClient,
  noteId: string,
  body: UpdateReviewNoteRequest,
): Promise<ReviewNote> {
  return call<ReviewNote>(client, 'PATCH', gitReviewRoutes.note(noteId), body);
}

/** `DELETE /api/notes/{id}` */
export function deleteReviewNote(
  client: WorkspaceHttpClient,
  noteId: string,
): Promise<{ deleted: boolean }> {
  return call<{ deleted: boolean }>(client, 'DELETE', gitReviewRoutes.note(noteId));
}

/** `POST /api/workspaces/{id}/notes/send` */
export function sendReviewNotes(
  client: WorkspaceHttpClient,
  workspaceId: string,
  body: SendReviewNotesRequest,
): Promise<SendReviewNotesResponse> {
  return call<SendReviewNotesResponse>(client, 'POST', gitReviewRoutes.notesSend(workspaceId), body);
}

/** `POST /api/workspaces/{id}/git/checks/fix` */
export function fixPrChecks(
  client: WorkspaceHttpClient,
  workspaceId: string,
  body: FixChecksRequest = {},
): Promise<FixChecksResponse> {
  return call<FixChecksResponse>(client, 'POST', gitReviewRoutes.checksFix(workspaceId), body);
}
