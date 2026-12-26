import { describe, expect, it } from 'vitest';
import type { QuotaBlockInfo, SessionRecord } from '../../api/types';
import { botSessionRows, isLiveSession } from './botSessionRows';

const quota: QuotaBlockInfo = {
  provider: 'claude',
  provider_label: 'Claude',
  window_label: '5h',
  resets_at: '2026-12-26T17:20:00Z',
  resume_at: '2026-12-26T17:25:00Z',
  raw_message: 'limit reached',
  hit_at: '2026-12-26T16:00:00Z',
  auto_resume_scheduled: true,
  auto_resume_at: '2026-12-26T17:25:00Z',
};

const session = (id: string, patch: Partial<SessionRecord> = {}): SessionRecord =>
  ({
    id,
    project_id: 'p1',
    parent_session_id: null,
    agent: 'coder',
    title: id,
    status: 'idle',
    created_at: '2026-12-26T16:00:00Z',
    updated_at: '2026-12-26T16:00:00Z',
    ...patch,
  }) as SessionRecord;

describe('botSessionRows quota filtering', () => {
  it('treats non-quota faulted sessions as live, but not quota-blocked faulted ones', () => {
    expect(isLiveSession(session('crash', { status: 'faulted' }))).toBe(true);
    expect(isLiveSession(session('quota', { status: 'faulted', quota_blocked: quota }))).toBe(false);
    expect(isLiveSession(session('running', { status: 'running', quota_blocked: quota }))).toBe(true);
  });

  it('hides quota-faulted workers when folded unless active, and shows them when expanded', () => {
    const rows = [
      session('quota-worker', { status: 'faulted', quota_blocked: quota }),
      session('crash-worker', { status: 'faulted' }),
      session('idle-worker', { status: 'idle' }),
    ];

    expect(botSessionRows(rows, { expanded: false }).rows.map((s) => s.id)).toEqual(['crash-worker']);
    expect(botSessionRows(rows, { expanded: false, activeSessionId: 'quota-worker' }).rows.map((s) => s.id)).toEqual([
      'quota-worker',
      'crash-worker',
    ]);
    expect(botSessionRows(rows, { expanded: true }).rows.map((s) => s.id)).toEqual([
      'quota-worker',
      'crash-worker',
      'idle-worker',
    ]);
  });
});
