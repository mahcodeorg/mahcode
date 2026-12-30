import { ApiError } from '../../../api/errors';
import type { ApiClient } from '../../../api/http';
import type {
  CreateMemoryInput,
  ListMemoriesQuery,
  MemoryKind,
  MemoryRecord,
  MemoryScope,
  ReflectionRunRecord,
  ReflectionSettings,
} from '../../../api/memoryTypes';
import type { ProjectRecord } from '../../../api/types';

/** Runs fetched for the history list (server clamps at 200). */
export const RUNS_FETCH_LIMIT = 50;
/** Runs visible before "Show more". */
export const RUNS_PREVIEW_COUNT = 5;

export const MEMORY_KINDS: { value: MemoryKind; label: string }[] = [
  { value: 'user_preference', label: 'User preference' },
  { value: 'coding_style', label: 'Coding style' },
  { value: 'project_fact', label: 'Project fact' },
  { value: 'workflow', label: 'Workflow' },
  { value: 'tooling', label: 'Tooling' },
  { value: 'correction', label: 'Correction' },
  { value: 'other', label: 'Other' },
];

export const MEMORY_KIND_LABELS: Record<MemoryKind, string> = {
  user_preference: 'User preference',
  coding_style: 'Coding style',
  project_fact: 'Project fact',
  workflow: 'Workflow',
  tooling: 'Tooling',
  correction: 'Correction',
  other: 'Other',
};

export type MemoryStatusFilter = 'active,pinned' | 'active' | 'pinned' | 'superseded' | 'rejected' | 'all';

export const MEMORY_STATUS_FILTERS: { value: MemoryStatusFilter; label: string }[] = [
  { value: 'active,pinned', label: 'Active + Pinned' },
  { value: 'active', label: 'Active' },
  { value: 'pinned', label: 'Pinned' },
  { value: 'superseded', label: 'Superseded' },
  { value: 'rejected', label: 'Rejected' },
  { value: 'all', label: 'All statuses' },
];

export interface MemoriesFilterState {
  scope: 'all' | MemoryScope;
  projectId: string;
  kind: 'all' | MemoryKind;
  status: MemoryStatusFilter;
  q: string;
}

export const DEFAULT_MEMORIES_FILTER: MemoriesFilterState = {
  scope: 'all',
  projectId: '',
  kind: 'all',
  status: 'active,pinned',
  q: '',
};

export function buildMemoriesQuery(filter: MemoriesFilterState, limit = 500): ListMemoriesQuery {
  const query: ListMemoriesQuery = { limit };
  if (filter.scope !== 'all') query.scope = filter.scope;
  if (filter.scope === 'project' && filter.projectId) query.project_id = filter.projectId;
  if (filter.kind !== 'all') query.kind = filter.kind;
  if (filter.status !== 'all') query.status = filter.status;
  if (filter.q.trim()) query.q = filter.q.trim();
  return query;
}

export function isSettingsDirty(saved: ReflectionSettings, draft: ReflectionSettings): boolean {
  return (
    saved.enabled !== draft.enabled ||
    (saved.model ?? null) !== (draft.model ?? null) ||
    saved.run_at !== draft.run_at ||
    saved.min_idle_minutes !== draft.min_idle_minutes ||
    saved.max_sessions_per_run !== draft.max_sessions_per_run ||
    saved.expose_to_agents !== draft.expose_to_agents
  );
}

export function runNowDisabledReason(
  draft: ReflectionSettings,
  saved: ReflectionSettings,
  running: boolean,
): string | null {
  if (running) return 'Reflection run is already in progress';
  if (!draft.model?.trim()) return 'Select a reflection model first';
  if ((saved.model ?? null) !== (draft.model ?? null)) {
    return 'Save settings to use the newly selected model';
  }
  return null;
}

export function memoryErrorMessage(error: unknown): string {
  if (error instanceof ApiError) return error.detail || error.message;
  if (error instanceof Error) return error.message;
  return String(error);
}

export type ReflectionSocketEvent =
  | { type: 'reflection_started'; run_id: string }
  | {
      type: 'reflection_finished';
      run_id: string;
      status: string;
      added: number;
      updated: number;
      superseded: number;
      sessions_seen: number;
    };

export function reflectionEventOf(message: unknown): ReflectionSocketEvent | null {
  if (!message || typeof message !== 'object') return null;
  const record = message as Record<string, unknown>;
  if (record.kind !== 'event') return null;
  if (record.type === 'reflection_started' && typeof record.run_id === 'string') {
    return { type: 'reflection_started', run_id: record.run_id };
  }
  if (record.type === 'reflection_finished' && typeof record.run_id === 'string') {
    return {
      type: 'reflection_finished',
      run_id: record.run_id,
      status: typeof record.status === 'string' ? record.status : 'succeeded',
      added: typeof record.added === 'number' ? record.added : 0,
      updated: typeof record.updated === 'number' ? record.updated : 0,
      superseded: typeof record.superseded === 'number' ? record.superseded : 0,
      sessions_seen: typeof record.sessions_seen === 'number' ? record.sessions_seen : 0,
    };
  }
  return null;
}

export function projectNameFor(projectId: string | null, projects: ProjectRecord[]): string {
  if (!projectId) return 'Project';
  return projects.find((p) => p.id === projectId)?.name ?? projectId;
}

export function hasRunningReflection(runs: ReflectionRunRecord[]): boolean {
  return runs.some((r) => r.status === 'running');
}

export type ReflectionLoadPart<T> = { ok: true; value: T } | { ok: false; error: string };

export interface ReflectionLoadResult {
  settings: ReflectionLoadPart<ReflectionSettings>;
  runs: ReflectionLoadPart<ReflectionRunRecord[]>;
}

export async function loadReflectionState(
  api: Pick<ApiClient, 'getMemorySettings' | 'listMemoryRuns'>,
): Promise<ReflectionLoadResult> {
  const [settingsRes, runsRes] = await Promise.allSettled([
    api.getMemorySettings(),
    api.listMemoryRuns(RUNS_FETCH_LIMIT),
  ]);
  return {
    settings:
      settingsRes.status === 'fulfilled'
        ? { ok: true, value: settingsRes.value }
        : { ok: false, error: memoryErrorMessage(settingsRes.reason) },
    runs:
      runsRes.status === 'fulfilled'
        ? { ok: true, value: runsRes.value }
        : { ok: false, error: memoryErrorMessage(runsRes.reason) },
  };
}

export async function saveReflectionSettings(
  api: Pick<ApiClient, 'updateMemorySettings'>,
  draft: ReflectionSettings,
): Promise<ReflectionSettings> {
  return api.updateMemorySettings({
    ...draft,
    model: draft.model?.trim() || null,
  });
}

export async function triggerReflectionNow(
  api: Pick<ApiClient, 'triggerMemoryReflection'>,
): Promise<'started' | 'already_running'> {
  try {
    await api.triggerMemoryReflection();
    return 'started';
  } catch (error) {
    if (error instanceof ApiError && error.status === 409) {
      return 'already_running';
    }
    throw error;
  }
}

export async function togglePinMemory(
  api: Pick<ApiClient, 'updateMemory'>,
  memory: Pick<MemoryRecord, 'id' | 'status'>,
): Promise<MemoryRecord> {
  const nextStatus = memory.status === 'pinned' ? 'active' : 'pinned';
  return api.updateMemory(memory.id, { status: nextStatus });
}

export async function editMemoryContent(
  api: Pick<ApiClient, 'updateMemory'>,
  id: string,
  content: string,
): Promise<MemoryRecord> {
  return api.updateMemory(id, { content: content.trim() });
}

export async function rejectMemory(
  api: Pick<ApiClient, 'updateMemory'>,
  id: string,
): Promise<MemoryRecord> {
  return api.updateMemory(id, { status: 'rejected' });
}

export async function removeMemory(api: Pick<ApiClient, 'deleteMemory'>, id: string): Promise<void> {
  return api.deleteMemory(id);
}

export async function addMemory(
  api: Pick<ApiClient, 'createMemory'>,
  input: CreateMemoryInput,
): Promise<MemoryRecord> {
  return api.createMemory({
    ...input,
    content: input.content.trim(),
    project_id: input.scope === 'project' ? input.project_id ?? null : null,
  });
}
