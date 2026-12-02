// Types for long-term memory and nightly reflection endpoints (`/api/memory/*`, `/api/memories/*`).
// Kept in sync with `crates/mahcode-server/src/memory_settings.rs` and `db_memories_types.rs`.

export type MemoryScope = 'global' | 'project';

export type MemoryKind =
  | 'user_preference'
  | 'coding_style'
  | 'project_fact'
  | 'workflow'
  | 'tooling'
  | 'correction'
  | 'other';

export type MemoryStatus = 'active' | 'superseded' | 'rejected' | 'pinned';

export type MemorySource = 'reflection' | 'agent' | 'user';

export type ReflectionTrigger = 'schedule' | 'manual';

export type ReflectionRunStatus = 'running' | 'succeeded' | 'failed' | 'cancelled';

export interface ReflectionSettings {
  enabled: boolean;
  model: string | null;
  /** `HH:MM` in local time. */
  run_at: string;
  min_idle_minutes: number;
  max_sessions_per_run: number;
  expose_to_agents: boolean;
}

export const DEFAULT_REFLECTION_SETTINGS: ReflectionSettings = {
  enabled: false,
  model: null,
  run_at: '03:00',
  min_idle_minutes: 60,
  max_sessions_per_run: 50,
  expose_to_agents: true,
};

export interface ReflectionRunRecord {
  id: string;
  trigger: ReflectionTrigger;
  model: string;
  started_at: string;
  finished_at: string | null;
  status: ReflectionRunStatus;
  sessions_seen: number;
  added: number;
  updated: number;
  superseded: number;
  input_tokens: number | null;
  output_tokens: number | null;
  error: string | null;
}

export interface MemoryRecord {
  id: string;
  scope: MemoryScope;
  project_id: string | null;
  kind: MemoryKind;
  content: string;
  evidence_json: string;
  confidence: number;
  confirm_count: number;
  status: MemoryStatus;
  source: MemorySource;
  superseded_by: string | null;
  created_at: string;
  updated_at: string;
  last_confirmed_at: string;
}

export interface ListMemoriesQuery {
  scope?: MemoryScope;
  project_id?: string;
  status?: string;
  kind?: MemoryKind;
  q?: string;
  limit?: number;
  offset?: number;
}

export interface CreateMemoryInput {
  scope?: MemoryScope;
  project_id?: string | null;
  kind?: MemoryKind;
  content: string;
}

export interface UpdateMemoryInput {
  content?: string;
  kind?: MemoryKind;
  status?: MemoryStatus;
}
