import { describe, expect, it, vi } from 'vitest';
import { ApiError } from '../../../api/errors';
import { DEFAULT_REFLECTION_SETTINGS, type MemoryRecord } from '../../../api/memoryTypes';
import {
  addMemory,
  buildMemoriesQuery,
  DEFAULT_MEMORIES_FILTER,
  editMemoryContent,
  isSettingsDirty,
  loadReflectionState,
  memoryErrorMessage,
  reflectionEventOf,
  rejectMemory,
  removeMemory,
  runNowDisabledReason,
  saveReflectionSettings,
  togglePinMemory,
  triggerReflectionNow,
} from './memoryState';

function sampleMemory(overrides: Partial<MemoryRecord> = {}): MemoryRecord {
  return {
    id: 'mem-1',
    scope: 'global',
    project_id: null,
    kind: 'coding_style',
    content: 'Use early returns',
    evidence_json: '[]',
    confidence: 0.9,
    confirm_count: 2,
    status: 'active',
    source: 'reflection',
    superseded_by: null,
    created_at: '2026-12-01T10:00:00Z',
    updated_at: '2026-12-01T10:00:00Z',
    last_confirmed_at: '2026-12-01T10:00:00Z',
    ...overrides,
  };
}

describe('memoryState settings & reflection', () => {
  it('loads settings and runs, tracks dirty state, and saves settings', async () => {
    const saved = { ...DEFAULT_REFLECTION_SETTINGS, model: 'openai/gpt-4o-mini', enabled: true };
    const api = {
      getMemorySettings: vi.fn().mockResolvedValue(saved),
      listMemoryRuns: vi.fn().mockResolvedValue([]),
      updateMemorySettings: vi.fn().mockImplementation(async (s) => s),
    };

    const loaded = await loadReflectionState(api);
    expect(loaded.settings).toEqual({ ok: true, value: saved });
    expect(loaded.runs).toEqual({ ok: true, value: [] });
    expect(isSettingsDirty(saved, { ...saved })).toBe(false);

    const draft = { ...saved, min_idle_minutes: 90 };
    expect(isSettingsDirty(saved, draft)).toBe(true);

    const updated = await saveReflectionSettings(api, draft);
    expect(api.updateMemorySettings).toHaveBeenCalledWith(draft);
    expect(isSettingsDirty(updated, draft)).toBe(false);
  });

  it('settles settings and runs independently when one fails', async () => {
    const saved = { ...DEFAULT_REFLECTION_SETTINGS, model: 'openai/gpt-4o-mini', enabled: true };
    const runsFailApi = {
      getMemorySettings: vi.fn().mockResolvedValue(saved),
      listMemoryRuns: vi.fn().mockRejectedValue(new ApiError('500 runs failed', 500, 'internal', 'Runs DB down')),
    };
    const res1 = await loadReflectionState(runsFailApi);
    expect(res1.settings).toEqual({ ok: true, value: saved });
    expect(res1.runs).toEqual({ ok: false, error: 'Runs DB down' });

    const settingsFailApi = {
      getMemorySettings: vi.fn().mockRejectedValue(new Error('Settings timeout')),
      listMemoryRuns: vi.fn().mockResolvedValue([]),
    };
    const res2 = await loadReflectionState(settingsFailApi);
    expect(res2.settings).toEqual({ ok: false, error: 'Settings timeout' });
    expect(res2.runs).toEqual({ ok: true, value: [] });
  });

  it('disables Run now when no model is configured or when running', () => {
    expect(runNowDisabledReason(DEFAULT_REFLECTION_SETTINGS, DEFAULT_REFLECTION_SETTINGS, false)).toBe(
      'Select a reflection model first',
    );
    const withModel = { ...DEFAULT_REFLECTION_SETTINGS, model: 'openai/gpt-4o-mini' };
    expect(runNowDisabledReason(withModel, withModel, false)).toBeNull();
    expect(runNowDisabledReason(withModel, DEFAULT_REFLECTION_SETTINGS, false)).toBe(
      'Save settings to use the newly selected model',
    );
    expect(runNowDisabledReason(withModel, withModel, true)).toBe('Reflection run is already in progress');
  });

  it('treats 409 conflict on triggerReflectionNow as already_running', async () => {
    const api = {
      triggerMemoryReflection: vi
        .fn()
        .mockResolvedValueOnce({ started: true })
        .mockRejectedValueOnce(new ApiError('409 reflection run already in progress', 409, 'already_running')),
    };

    expect(await triggerReflectionNow(api)).toBe('started');
    expect(await triggerReflectionNow(api)).toBe('already_running');
  });

  it('parses reflection_started and reflection_finished WS events', () => {
    expect(reflectionEventOf({ kind: 'event', type: 'reflection_started', run_id: 'r1' })).toEqual({
      type: 'reflection_started',
      run_id: 'r1',
    });
    expect(
      reflectionEventOf({
        kind: 'event',
        type: 'reflection_finished',
        run_id: 'r1',
        status: 'succeeded',
        added: 2,
        updated: 1,
        superseded: 0,
        sessions_seen: 4,
      }),
    ).toEqual({
      type: 'reflection_finished',
      run_id: 'r1',
      status: 'succeeded',
      added: 2,
      updated: 1,
      superseded: 0,
      sessions_seen: 4,
    });
    expect(reflectionEventOf({ kind: 'event', type: 'session_created' })).toBeNull();
  });

  it('extracts server detail from ApiError', () => {
    const err = new ApiError('400 bad model', 400, 'invalid_input', 'reflection model cannot use Claude Code');
    expect(memoryErrorMessage(err)).toBe('reflection model cannot use Claude Code');
  });
});

describe('memoryState memory row actions & filters', () => {
  it('builds query params with default active+pinned status', () => {
    expect(buildMemoriesQuery(DEFAULT_MEMORIES_FILTER)).toEqual({
      limit: 500,
      status: 'active,pinned',
    });
    expect(
      buildMemoriesQuery({
        scope: 'project',
        projectId: 'proj-1',
        kind: 'workflow',
        status: 'all',
        q: '  cargo  ',
      }),
    ).toEqual({
      limit: 500,
      scope: 'project',
      project_id: 'proj-1',
      kind: 'workflow',
      q: 'cargo',
    });
  });

  it('calls the right endpoints for pin/unpin, edit, reject, delete, and add', async () => {
    const api = {
      updateMemory: vi.fn().mockImplementation(async (id, patch) => sampleMemory({ id, ...patch })),
      deleteMemory: vi.fn().mockResolvedValue(undefined),
      createMemory: vi.fn().mockImplementation(async (input) => sampleMemory({ id: 'mem-new', ...input })),
    };

    await togglePinMemory(api, sampleMemory({ id: 'm1', status: 'active' }));
    expect(api.updateMemory).toHaveBeenLastCalledWith('m1', { status: 'pinned' });

    await togglePinMemory(api, sampleMemory({ id: 'm1', status: 'pinned' }));
    expect(api.updateMemory).toHaveBeenLastCalledWith('m1', { status: 'active' });

    await editMemoryContent(api, 'm1', '  Updated rule  ');
    expect(api.updateMemory).toHaveBeenLastCalledWith('m1', { content: 'Updated rule' });

    await rejectMemory(api, 'm1');
    expect(api.updateMemory).toHaveBeenLastCalledWith('m1', { status: 'rejected' });

    await removeMemory(api, 'm1');
    expect(api.deleteMemory).toHaveBeenCalledWith('m1');

    await addMemory(api, { scope: 'project', project_id: 'p1', kind: 'tooling', content: '  Use vitest  ' });
    expect(api.createMemory).toHaveBeenCalledWith({
      scope: 'project',
      project_id: 'p1',
      kind: 'tooling',
      content: 'Use vitest',
    });
  });
});
