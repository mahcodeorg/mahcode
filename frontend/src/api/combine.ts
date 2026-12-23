// API client helpers and wire types for multi-session combine jobs.
// Mirrors crates/mahcode-server/src/routes_combine.rs and combine_state.rs.

import type { ApiClient } from './http';
import type { Timestamp, Uuid, ModelRetry } from './types';

export type CombineJobStatus =
  | 'summarizing'
  | 'synthesizing'
  | 'saving_memory'
  | 'committing'
  | 'cleaning_up'
  | 'done'
  | 'paused'
  | 'failed';

export interface CombineJobView {
  job_id: string;
  project_id: string;
  workspace_id: string | null;
  title: string | null;
  status: CombineJobStatus;
  model: string | null;
  delete_sources: boolean;
  save_memory: boolean;
  completed: number;
  total: number;
  session_ids: Uuid[];
  target_session_id: Uuid | null;
  error: string | null;
  /** Live only: a model request of this job waits to be repeated. */
  retry?: ModelRetry | null;
  /** Live only: every pending model request of this job waits for a free slot. */
  queued?: boolean;
  created_at: Timestamp;
  updated_at: Timestamp;
}

/** Live combine lock snapshot projected onto `GET /api/sessions/{id}`. */
export interface ActiveCombine {
  job_id: string;
  stage: string;
  completed: number;
  total: number;
  status: string;
  error?: string | null;
}

export interface StartCombineRequest {
  session_ids: Uuid[];
  delete_sources?: boolean;
  save_memory?: boolean;
  title?: string;
}

export interface CancelCombineResponse {
  cancelled: boolean;
  job_id: string;
  unlocked_session_ids: Uuid[];
}

export type CombineEvent =
  | {
      type: 'session_combine_updated';
      job_id: string;
      project_id: string;
      status: string;
      completed: number;
      total: number;
      session_ids: Uuid[];
      target_session_id?: Uuid | null;
      error?: string | null;
    }
  | {
      type: 'session_combine_retry';
      job_id: string;
      session_ids: Uuid[];
      attempt: number;
      max_retries: number;
      retry_in_seconds: number;
      error: string;
    }
  | {
      type: 'session_combine_queued';
      job_id: string;
      session_ids: Uuid[];
      waiting: boolean;
    }
  | {
      type: 'session_combine_removed';
      job_id: string;
      session_ids: Uuid[];
    };

export function isCombinePausedOrFailed(status: string): boolean {
  return status === 'paused' || status === 'failed';
}

export function isCombineActive(status: string): boolean {
  return (
    status === 'summarizing' ||
    status === 'synthesizing' ||
    status === 'saving_memory' ||
    status === 'committing' ||
    status === 'cleaning_up'
  );
}

/** Human-readable live progress label for a combine job stage. */
export function combineStageLabel(status: string, completed: number, total: number): string {
  switch (status) {
    case 'summarizing':
      return total > 0 ? `Summarizing ${completed}/${total}…` : 'Summarizing…';
    case 'synthesizing':
      return 'Cross-referencing summaries…';
    case 'saving_memory':
      return 'Saving to memory…';
    case 'committing':
      return 'Creating combined session…';
    case 'cleaning_up':
      return 'Cleaning up…';
    case 'paused':
      return 'Combine paused';
    case 'failed':
      return 'Combine failed';
    case 'done':
      return 'Combined';
    default:
      return 'Combining…';
  }
}

export function listCombineJobs(api: ApiClient): Promise<CombineJobView[]> {
  return api.workspaceClient().request('GET', '/api/sessions/combine');
}

export function startCombineSessions(
  api: ApiClient,
  req: StartCombineRequest,
): Promise<CombineJobView> {
  return api.workspaceClient().request('POST', '/api/sessions/combine', req);
}

export function resumeCombineJob(api: ApiClient, jobId: string): Promise<CombineJobView> {
  return api
    .workspaceClient()
    .request('POST', `/api/sessions/combine/${encodeURIComponent(jobId)}/resume`, {});
}

export function cancelCombineJob(api: ApiClient, jobId: string): Promise<CancelCombineResponse> {
  return api
    .workspaceClient()
    .request('POST', `/api/sessions/combine/${encodeURIComponent(jobId)}/cancel`, {});
}
