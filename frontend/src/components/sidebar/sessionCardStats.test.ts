import { describe, expect, it } from 'vitest';
import type { SessionRecord } from '../../api/types';
import { buildSessionDetail, createdAgeWords, shortModelName, contextGauge, formatCreatedAge, formatSpan } from './sessionCardStats';

const NOW = Date.parse('2026-12-21T12:00:00Z');

function session(patch: Partial<SessionRecord> = {}): SessionRecord {
  return {
    id: 'abcdef12-0000-0000-0000-000000000000',
    project_id: 'p',
    parent_session_id: null,
    agent: 'coder',
    title: 'Fix login',
    status: 'idle',
    created_at: '2026-12-18T08:00:00Z',
    updated_at: '2026-12-21T11:00:00Z',
    ...patch,
  } as SessionRecord;
}

describe('contextGauge', () => {
  it('computes percent, label and the ok level', () => {
    const g = contextGauge(84_000, 200_000);
    expect(g.percent).toBe(42);
    expect(g.label).toBe('42% · 84k/200k');
    expect(g.level).toBe('ok');
    expect(g.ratio).toBeCloseTo(0.42);
  });

  it('warns at 70% and is dangerous at 90%', () => {
    expect(contextGauge(139_999, 200_000).level).toBe('ok');
    expect(contextGauge(140_000, 200_000).level).toBe('warn');
    expect(contextGauge(179_999, 200_000).level).toBe('warn');
    expect(contextGauge(180_000, 200_000).level).toBe('danger');
  });

  it('shows ctx — when the context is unknown', () => {
    for (const unknown of [null, undefined, 0]) {
      const g = contextGauge(unknown, 200_000);
      expect(g.label).toBe('ctx —');
      expect(g.ratio).toBeNull();
    }
  });

  it('shows plain tokens without a window, and never a percent above the window', () => {
    expect(contextGauge(84_000, null).label).toBe('84k');
    const over = contextGauge(300_000, 200_000);
    expect(over.percent).toBeNull();
    expect(over.label).toBe('>100% · 300k/200k');
  });
});

describe('formatCreatedAge / formatSpan', () => {
  it('formats compact ages', () => {
    expect(formatCreatedAge('2026-12-21T11:59:30Z', NOW)).toBe('now');
    expect(formatCreatedAge('2026-12-21T11:15:00Z', NOW)).toBe('45m');
    expect(formatCreatedAge('2026-12-21T07:00:00Z', NOW)).toBe('5h');
    expect(formatCreatedAge('2026-12-18T12:00:00Z', NOW)).toBe('3d');
    expect(formatCreatedAge('2026-11-21T12:00:00Z', NOW)).toBe('4w');
    expect(formatCreatedAge('2026-04-21T12:00:00Z', NOW)).toBe('8mo');
    expect(formatCreatedAge('bad', NOW)).toBe('');
  });

  it('formats spans with two units', () => {
    expect(formatSpan(40_000)).toBe('40s');
    expect(formatSpan(5 * 60_000)).toBe('5m');
    expect(formatSpan((2 * 60 + 15) * 60_000)).toBe('2h 15m');
    expect(formatSpan((3 * 24 + 4) * 3_600_000)).toBe('3d 4h');
  });
});

describe('buildSessionDetail', () => {
  it('lists the requested rows for an idle session', () => {
    const detail = buildSessionDetail(
      session({
        selected_model: 'x/model',
        last_message_at: '2026-12-21T09:00:00Z',
        message_count: 12,
        context_tokens: 100_000,
        working_dir: '/tmp/wt',
        ttl_seconds: 7200,
        automation_id: 'auto-1',
      }),
      { contextWindow: 200_000, nowMs: NOW, automationName: 'Nightly' },
    );
    expect(detail.title).toBe('Fix login');
    expect(detail.statusLabel).toBe('Idle');
    expect(detail.model).toBe('x/model');
    expect(detail.gauge.percent).toBe(50);
    const byLabel = Object.fromEntries(detail.rows.map((r) => [r.label, r]));
    expect(byLabel.Created?.hint).toBe('3d ago');
    expect(byLabel['Last message']?.hint).toBe('3h ago');
    // created 12-18 08:00 -> last message 12-21 09:00
    expect(byLabel.Lifetime?.value).toBe('3d 1h');
    expect(byLabel.Messages?.value).toBe('12');
    expect(byLabel.Directory?.value).toBe('/tmp/wt');
    expect(byLabel['Auto-delete']?.value).toBe('after 2h idle');
    expect(byLabel.Automation?.value).toBe('Nightly');
    expect(byLabel.Parent).toBeUndefined();
  });

  it('counts lifetime to now while running and tolerates missing stats', () => {
    const detail = buildSessionDetail(session({ status: 'running', parent_session_id: 'deadbeef-1' }), { nowMs: NOW });
    const byLabel = Object.fromEntries(detail.rows.map((r) => [r.label, r]));
    expect(byLabel.Lifetime?.value).toBe('3d 4h');
    expect(byLabel.Lifetime?.hint).toBe('and counting');
    expect(byLabel['Last message']?.value).toBe('None yet');
    expect(byLabel.Messages).toBeUndefined();
    expect(byLabel.Parent?.value).toBe('deadbeef');
    expect(detail.gauge.label).toBe('ctx —');
  });
});

describe('card label pieces', () => {
  it('splits the gauge into an always-visible percent and an optional tokens text', () => {
    const g = contextGauge(84_000, 200_000);
    expect(g.percentLabel).toBe('42%');
    expect(g.tokensLabel).toBe('84k/200k');
    expect(contextGauge(null, 200_000).percentLabel).toBe('—');
    expect(contextGauge(84_000, null).tokensLabel).toBeNull();
  });

  it('shortens model ids', () => {
    expect(shortModelName('anthropic/claude-opus-5-5')).toBe('opus 5.5');
    expect(shortModelName('claude-sonnet-4-5-20250929')).toBe('sonnet 4.5');
    expect(shortModelName('google/gemini-3-pro-high')).toBe('gemini 3 pro');
    expect(shortModelName('deepseek/deepseek-v4')).toBe('deepseek v4');
    expect(shortModelName(null)).toBeNull();
  });

  it('spells out the created age', () => {
    expect(createdAgeWords('2026-12-21T11:13:00Z', NOW)).toBe('47 minutes ago');
    expect(createdAgeWords('2026-12-20T12:00:00Z', NOW)).toBe('1 day ago');
    expect(createdAgeWords('2026-12-21T11:59:50Z', NOW)).toBe('just now');
  });
});

describe('context window precedence and overflow', () => {
  it('prefers the engine-reported window over the catalog window', () => {
    const detail = buildSessionDetail(session({ context_tokens: 305_278, context_window: 1_000_000 }), { contextWindow: 200_000, nowMs: NOW });
    expect(detail.gauge.percent).toBe(31);
    expect(detail.gauge.window).toBe(1_000_000);
  });

  it('shows >100% in the danger state when tokens exceed the window', () => {
    const g = contextGauge(305_278, 200_000);
    expect(g.level).toBe('danger');
    expect(g.percentLabel).toBe('>100%');
    expect(g.label).toBe('>100% · 305k/200k');
  });
});
