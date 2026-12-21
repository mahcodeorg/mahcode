import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { DEFAULT_REFLECTION_SETTINGS, type MemoryRecord, type ReflectionRunRecord } from '../../../api/memoryTypes';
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
  it('renders heading and both sections', () => {
    const html = renderToStaticMarkup(<MemoryTab models={MODELS} projects={PROJECTS} />);
    expect(html).toContain('Memory');
    expect(html).toContain('Self-reflection');
    expect(html).toContain('Memories');
  });
});
