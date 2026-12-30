// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ApiClient } from '../../../api/http';
import {
  DEFAULT_REFLECTION_SETTINGS,
  type MemoryRecord,
  type ReflectionRunRecord,
  type ReflectionSettings,
} from '../../../api/memoryTypes';
import type { ModelInfo, ProjectRecord } from '../../../api/types';
import { MemoriesSection } from './MemoriesSection';
import { DEFAULT_MEMORIES_FILTER } from './memoryState';
import { MemoryTab } from './MemoryTab';
import { ReflectionSection } from './ReflectionSection';

const MODELS: ModelInfo[] = [
  { id: 'openai/gpt-4o-mini', name: 'GPT-4o mini', provider: 'openai', status: 'available', isActive: true },
  { id: 'claude-code/sonnet', name: 'Claude Sonnet', provider: 'claude-code', status: 'available', isActive: false },
];

const PROJECTS: ProjectRecord[] = [
  { id: 'p1', name: 'mahcode', path: '/work/mahcode', created_at: '2026-12-01T00:00:00Z' },
];

const RUNS: ReflectionRunRecord[] = [
  {
    id: 'run-1',
    trigger: 'manual',
    model: 'openai/gpt-4o-mini',
    started_at: '2026-12-02T20:00:00Z',
    finished_at: '2026-12-02T20:01:00Z',
    status: 'failed',
    sessions_seen: 4,
    added: 2,
    updated: 1,
    superseded: 1,
    input_tokens: 1000,
    output_tokens: 200,
    error: 'Rate limit exceeded',
  },
];

const MEMORIES: MemoryRecord[] = [
  {
    id: 'm1',
    scope: 'project',
    project_id: 'p1',
    kind: 'workflow',
    content: 'Run cargo clippy before commit',
    evidence_json: '[]',
    confidence: 0.92,
    confirm_count: 3,
    status: 'pinned',
    source: 'reflection',
    superseded_by: null,
    created_at: '2026-12-01T00:00:00Z',
    updated_at: '2026-12-01T00:00:00Z',
    last_confirmed_at: '2026-12-02T10:00:00Z',
  },
];

const noop = () => {};
const asyncBool = async () => true;
const asyncVoid = async () => {};

describe('ReflectionSection', () => {
  it('disables Run now with tooltip when no model is selected and shows dirty Save button', () => {
    const html = renderToStaticMarkup(
      <ReflectionSection
        draft={{ ...DEFAULT_REFLECTION_SETTINGS, enabled: true }}
        saved={DEFAULT_REFLECTION_SETTINGS}
        models={MODELS}
        runs={RUNS}
        loading={false}
        saving={false}
        running={false}
        dirty
        error="Invalid model"
        onChange={noop}
        onSave={noop}
        onRunNow={noop}
      />,
    );

    expect(html).toContain('Nightly self-reflection');
    expect(html).toContain('Run at (local time)');
    expect(html).toContain('Let agents use memory');
    expect(html).toContain('memory_remember');
    expect(html).toContain('Claude Code');
    expect(html).toContain('Save changes');
    expect(html).toContain('title="Select a reflection model first"');
    expect(html).toContain('disabled=""');
    expect(html).toContain('Invalid model');
    expect(html).toContain('+2 ~1 ⤳1');
    expect(html).toContain('4s');
    expect(html).toContain('Rate limit exceeded');
  });

  it('enables Run now when saved model is present', () => {
    const withModel = { ...DEFAULT_REFLECTION_SETTINGS, model: 'openai/gpt-4o-mini' };
    const html = renderToStaticMarkup(
      <ReflectionSection
        draft={withModel}
        saved={withModel}
        models={MODELS}
        runs={[]}
        loading={false}
        saving={false}
        running={false}
        dirty={false}
        error={null}
        onChange={noop}
        onSave={noop}
        onRunNow={noop}
      />,
    );

    expect(html).toContain('GPT-4o mini');
    expect(html).toContain('Saved');
    expect(html).toContain('title="Run memory reflection now"');
  });
});

describe('MemoriesSection', () => {
  it('renders empty state explaining reflection and agent creation', () => {
    const html = renderToStaticMarkup(
      <MemoriesSection
        memories={[]}
        projects={PROJECTS}
        filter={DEFAULT_MEMORIES_FILTER}
        loading={false}
        error={null}
        onFilterChange={noop}
        onAdd={asyncBool}
        onTogglePin={asyncVoid}
        onEditContent={asyncBool}
        onReject={asyncVoid}
        onDelete={asyncVoid}
      />,
    );

    expect(html).toContain('nightly reflection');
    expect(html).toContain('saved by agents');
    expect(html).toContain('Add memory');
  });

  it('renders memory rows with project name, metadata, and row action buttons', () => {
    const html = renderToStaticMarkup(
      <MemoriesSection
        memories={MEMORIES}
        projects={PROJECTS}
        filter={DEFAULT_MEMORIES_FILTER}
        loading={false}
        error={null}
        onFilterChange={noop}
        onAdd={asyncBool}
        onTogglePin={asyncVoid}
        onEditContent={asyncBool}
        onReject={asyncVoid}
        onDelete={asyncVoid}
      />,
    );

    expect(html).toContain('Run cargo clippy before commit');
    expect(html).toContain('Workflow');
    expect(html).toContain('mahcode');
    expect(html).toContain('Pinned');
    expect(html).toContain('92%');
    expect(html).toContain('3×');
    expect(html).toContain('reflection');
    expect(html).toContain('aria-label="Unpin memory"');
    expect(html).toContain('aria-label="Edit memory"');
    expect(html).toContain('aria-label="Reject memory (won&#x27;t be relearned)"');
    expect(html).toContain('aria-label="Delete memory"');
  });
});

describe('MemoryTab', () => {
  let root: Root | null = null;
  let host: HTMLDivElement | null = null;

  afterEach(async () => {
    if (root) {
      await act(async () => {
        root?.unmount();
      });
      root = null;
    }
    host?.remove();
    host = null;
  });

  async function flush() {
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });
  }

  function makeApi(overrides: Partial<ApiClient> = {}): ApiClient {
    return {
      getMemorySettings: vi.fn().mockResolvedValue(DEFAULT_REFLECTION_SETTINGS),
      listMemoryRuns: vi.fn().mockResolvedValue([]),
      listMemories: vi.fn().mockResolvedValue([]),
      updateMemorySettings: vi.fn().mockImplementation(async (s) => s),
      ...overrides,
    } as unknown as ApiClient;
  }

  it('renders heading and both sections', () => {
    const html = renderToStaticMarkup(<MemoryTab models={MODELS} projects={PROJECTS} />);
    expect(html).toContain('Memory');
    expect(html).toContain('Self-reflection');
    expect(html).toContain('Memories');
  });

  it('blocks editing and PUT when settings fail to load, and loads real settings on Try again', async () => {
    const realSettings: ReflectionSettings = {
      enabled: true,
      model: 'openai/gpt-4o-mini',
      run_at: '02:30',
      min_idle_minutes: 45,
      max_sessions_per_run: 25,
      expose_to_agents: false,
    };
    const getMemorySettings = vi
      .fn()
      .mockRejectedValueOnce(new Error('Settings unavailable'))
      .mockResolvedValueOnce(realSettings);
    const updateMemorySettings = vi.fn().mockImplementation(async (s) => s);
    const api = makeApi({ getMemorySettings, updateMemorySettings });

    host = document.createElement('div');
    document.body.appendChild(host);
    root = createRoot(host);

    await act(async () => {
      root!.render(<MemoryTab api={api} models={MODELS} projects={PROJECTS} />);
    });
    await flush();

    expect(host.textContent).toContain('Settings unavailable');
    expect(host.querySelector('input[aria-label="Run at (local time)"]')).toBeNull();
    expect(host.querySelector('[role="switch"]')).toBeNull();

    const saveBtn = Array.from(host.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('Saved') || b.textContent?.includes('Save changes'),
    );
    expect(saveBtn?.disabled).toBe(true);
    await act(async () => {
      saveBtn?.click();
    });
    expect(updateMemorySettings).not.toHaveBeenCalled();

    const retryBtn = Array.from(host.querySelectorAll('button')).find((b) => b.textContent?.includes('Try again'));
    expect(retryBtn).toBeDefined();
    await act(async () => {
      retryBtn!.click();
    });
    await flush();

    expect(host.textContent).not.toContain('Settings unavailable');
    const runAtInput = host.querySelector<HTMLInputElement>('input[aria-label="Run at (local time)"]');
    expect(runAtInput?.value).toBe('02:30');
    const minIdleInput = host.querySelector<HTMLInputElement>('input[aria-label="Min idle minutes"]');
    expect(minIdleInput?.value).toBe('45');
    expect(host.textContent).toContain('GPT-4o mini');
  });

  it('shows real settings and allows saving when only the runs request fails', async () => {
    const realSettings: ReflectionSettings = {
      enabled: true,
      model: 'openai/gpt-4o-mini',
      run_at: '02:30',
      min_idle_minutes: 45,
      max_sessions_per_run: 25,
      expose_to_agents: false,
    };
    const updateMemorySettings = vi.fn().mockImplementation(async (s) => s);
    const api = makeApi({
      getMemorySettings: vi.fn().mockResolvedValue(realSettings),
      listMemoryRuns: vi.fn().mockRejectedValue(new Error('Runs unavailable')),
      updateMemorySettings,
    });

    host = document.createElement('div');
    document.body.appendChild(host);
    root = createRoot(host);

    await act(async () => {
      root!.render(<MemoryTab api={api} models={MODELS} projects={PROJECTS} />);
    });
    await flush();

    expect(host.textContent).toContain('Runs unavailable');
    expect(host.textContent).toContain('Recent runs');
    const runAtInput = host.querySelector<HTMLInputElement>('input[aria-label="Run at (local time)"]');
    expect(runAtInput?.value).toBe('02:30');

    const nightlySwitch = host.querySelector<HTMLButtonElement>('button[role="switch"][aria-label="Nightly self-reflection"]');
    expect(nightlySwitch?.getAttribute('aria-checked')).toBe('true');

    await act(async () => {
      nightlySwitch!.click();
    });

    const saveBtn = Array.from(host.querySelectorAll('button')).find((b) => b.textContent?.includes('Save changes'));
    expect(saveBtn?.disabled).toBe(false);

    await act(async () => {
      saveBtn!.click();
    });
    await flush();

    expect(updateMemorySettings).toHaveBeenCalledTimes(1);
    expect(updateMemorySettings).toHaveBeenCalledWith({
      ...realSettings,
      enabled: false,
    });
  });
});
