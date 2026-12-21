import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { SessionRecord } from '../../api/types';
import { SessionMiniRow } from './SessionMiniRow';

function row(patch: Partial<SessionRecord>): string {
  const session = {
    id: 's1',
    project_id: 'p1',
    title: 'Fix login',
    status: 'idle',
    updated_at: '2026-12-20T20:00:00Z',
    ...patch,
  } as SessionRecord;
  return renderToStaticMarkup(<SessionMiniRow session={session} />);
}

describe('SessionMiniRow engine icon', () => {
  it('shows the engine brand icon instead of the status mark for external engines', () => {
    const html = row({ selected_model: 'antigravity/gemini-3-pro' });
    expect(html).toContain('aria-label="Antigravity"');
    expect(html).not.toContain('role="img"');
  });

  it('keeps the status mark for native models', () => {
    const html = row({ selected_model: 'deepseek/deepseek-v4' });
    expect(html).not.toContain('aria-label="Antigravity"');
    expect(html).toContain('role="img"');
  });
});

describe('SessionMiniRow activity marker', () => {
  it('shows a purple spinner and a label while the session is being summarized', () => {
    const html = row({ activity: 'summarizing' });
    expect(html).toContain('data-testid="session-activity"');
    expect(html).toContain('Summarizing');
    expect(html).toContain('spinner-ring');
    expect(html).toContain('text-progress');
    expect(html).toContain('aria-label="Summarizing"');
  });

  it('labels a handoff run', () => {
    const html = row({ activity: 'handoff' });
    expect(html).toContain('Handing off');
  });

  it('labels a plain migration', () => {
    const html = row({ activity: 'migrating' });
    expect(html).toContain('Migrating');
  });

  it('shows no activity marker for an idle session', () => {
    const html = row({});
    expect(html).not.toContain('data-testid="session-activity"');
  });
});

describe('SessionMiniRow second line', () => {
  it('shows model, a context gauge and the created age on one meta line', () => {
    const html = row({
      selected_model: 'deepseek/deepseek-v4',
      context_tokens: 84_000,
      created_at: new Date(Date.now() - 3 * 86_400_000).toISOString(),
    });
    expect(html).toContain('data-testid="session-card-meta"');
    expect(html).toContain('>deepseek v4<');
    expect(html).toContain('data-testid="context-gauge"');
    // No catalog in a static render: the window is unknown, so the gauge shows plain tokens.
    expect(html).toContain('>84k<');
    expect(html).toContain('aria-label="Created 3 days ago"');
    expect(html).toContain('title="Last activity');
    // gauge first, then created, model and tokens (drop order is reversed)
    const order = ['context-gauge"', 'Created 3 days ago', 'session-card-model'].map((k) => html.indexOf(k));
    expect([...order].sort((a, b) => a - b)).toEqual(order);
  });

  it('falls back to ctx — when the context is unknown', () => {
    const html = row({});
    expect(html).toContain('ctx —');
    expect(html).toContain('text-faint');
  });

  it('marks running sessions and activity with their animated treatment', () => {
    expect(row({ status: 'running' })).toContain('session-card-running');
    const busy = row({ activity: 'handoff' });
    expect(busy).toContain('session-card-activity');
    expect(busy).toContain('spinner-ring');
  });

  it('does not render the hover panel until hovered', () => {
    expect(row({})).not.toContain('session-detail-panel');
  });
});
