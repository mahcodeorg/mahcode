// Wire shapes for the daemon's Automations API (legacy `/api` namespace).
//
// An automation is a named, scheduled prompt bound to a project. Each run
// creates a normal session in that project (with `automation_id` set).

import type { Timestamp } from './types';

/** Optional bounds shared by repeating schedules (RFC 3339 instants). */
export interface ScheduleWindow {
  active_from?: Timestamp | null;
  active_until?: Timestamp | null;
}

export type Schedule =
  | ({ type: 'cron'; expr: string; timezone: string } & ScheduleWindow)
  | ({ type: 'interval'; every_seconds: number; start_at?: Timestamp | null } & ScheduleWindow)
  | { type: 'once'; at: Timestamp };

export type OverlapPolicy = 'skip' | 'allow';
export type CatchUpPolicy = 'skip' | 'run_once';
export type RunTrigger = 'schedule' | 'manual' | 'catch_up';
export type RunStatus = 'running' | 'succeeded' | 'failed' | 'skipped';

export interface AutomationRun {
  id: string;
  automation_id: string;
  session_id: string | null;
  trigger: RunTrigger;
  scheduled_for: Timestamp;
  started_at: Timestamp;
  finished_at: Timestamp | null;
  status: RunStatus;
  error: string | null;
}

export interface Automation {
  id: string;
  name: string;
  project_id: string;
  project_name: string;
  prompt: string;
  schedule: Schedule;
  schedule_description: string;
  enabled: boolean;
  model: string | null;
  agent: string | null;
  session_ttl_seconds: number | null;
  overlap: OverlapPolicy;
  catch_up: CatchUpPolicy;
  next_run_at: Timestamp | null;
  last_run: AutomationRun | null;
  /** Optional Project Bot id: fires deliver a ping into the bot's live session. */
  target_bot_id?: string | null;
  created_at: Timestamp;
  updated_at: Timestamp;
}

export interface AutomationInput {
  name: string;
  project_id: string;
  prompt: string;
  schedule: Schedule;
  enabled?: boolean;
  model?: string | null;
  agent?: string | null;
  session_ttl_seconds?: number | null;
  overlap?: OverlapPolicy;
  catch_up?: CatchUpPolicy;
  target_bot_id?: string | null;
}

/** PATCH body: any subset; `session_ttl_seconds: null` clears the TTL. */
export type AutomationPatch = Partial<AutomationInput>;

export interface SchedulePreview {
  valid: boolean;
  error: string | null;
  description: string | null;
  next_runs: Timestamp[];
}

/** Error codes of a 400 response body `{error, message}`. */
export type AutomationErrorCode = 'invalid_schedule' | 'invalid_input';
