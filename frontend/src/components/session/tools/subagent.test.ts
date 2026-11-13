import { describe, expect, it } from 'vitest';
import type { ToolCard } from '../../../session/state';
import { childRefFor, isCloseKey, openChildAt, popChild, subagentElapsed, subagentLabel, subagentState } from './subagent';

const base: ToolCard = {
  callId: 'c1',
  name: 'subagent',
  args: { name: 'reviewer', display_name: 'Diff Reviewer', prompt: 'Review the\nchanges carefully' },
  output: null,
  isError: false,
  completed: false,
};

describe('subagent row model', () => {
  it('labels with display name and a single-line task', () => {
    expect(subagentLabel(base)).toEqual({ agent: 'Diff Reviewer', task: 'Review the changes carefully' });
    expect(subagentLabel({ ...base, child: { sessionId: 's', agent: 'From Event', status: 'running' } }).agent).toBe('From Event');
    expect(subagentLabel({ ...base, args: {} }).agent).toBe('agent');
  });

  it('derives running / completed / failed / unknown states', () => {
    expect(subagentState(base)).toBe('running');
    // Background spawn: the tool returned but the child still runs.
    expect(subagentState({ ...base, completed: true, child: { sessionId: 's', status: 'running' } })).toBe('running');
    expect(subagentState({ ...base, completed: true, child: { sessionId: 's', status: 'completed' } })).toBe('completed');
    expect(subagentState({ ...base, completed: true, isError: true })).toBe('failed');
    expect(subagentState({ ...base, completed: true, child: { sessionId: 's', status: 'unknown' } })).toBe('unknown');
  });

  it('computes live and final elapsed time', () => {
    const running = { ...base, child: { sessionId: 's', status: 'running' as const, startedAt: 1_000 } };
    expect(subagentElapsed(running, 6_000)).toBe(5_000);
    const done = { ...base, completed: true, child: { sessionId: 's', status: 'completed' as const, startedAt: 1_000, endedAt: 4_000 } };
    expect(subagentElapsed(done, 99_000)).toBe(3_000);
    const hydrated = { ...base, completed: true, child: { sessionId: 's', status: 'completed' as const, durationMs: 65_000 } };
    expect(subagentElapsed(hydrated, 0)).toBe(65_000);
    expect(subagentElapsed(base, 0)).toBeNull();
  });

  it('opens the linked child session id', () => {
    expect(childRefFor(base)).toBeNull();
    expect(childRefFor({ ...base, child: { sessionId: 'child-1', status: 'running' } })).toEqual({
      sessionId: 'child-1',
      agent: 'Diff Reviewer',
      status: 'running',
    });
  });
});

describe('overlay stack', () => {
  const a = { sessionId: 'a' };
  const b = { sessionId: 'b' };
  const c = { sessionId: 'c' };

  it('opening from the main transcript replaces the stack', () => {
    expect(openChildAt([a, b], -1, c)).toEqual([c]);
    expect(openChildAt([], -1, a)).toEqual([a]);
  });

  it('opening a nested child stacks above its parent and drops deeper levels', () => {
    expect(openChildAt([a], 0, b)).toEqual([a, b]);
    expect(openChildAt([a, b, c], 0, c)).toEqual([a, c]);
    expect(openChildAt([a, b], 1, b)).toEqual([a, b]);
  });

  it('Esc pops one level and closes the last overlay', () => {
    expect(isCloseKey({ key: 'Escape' })).toBe(true);
    expect(isCloseKey({ key: 'Escape', defaultPrevented: true })).toBe(false);
    expect(isCloseKey({ key: 'Enter' })).toBe(false);
    expect(popChild([a, b])).toEqual([a]);
    expect(popChild([a])).toEqual([]);
  });
});
