import { describe, expect, it } from 'vitest';
import { resolveLayoutWorkspaceId } from './layoutAnchor';

const child = { id: 'c1', workspace_id: 'w2' };

describe('resolveLayoutWorkspaceId', () => {
  it('keeps the anchor without an active session', () => {
    expect(resolveLayoutWorkspaceId('w1', null, [])).toBe('w1');
  });
  it('keeps the anchor for a session of the same workspace', () => {
    expect(resolveLayoutWorkspaceId('w1', { id: 'a', workspace_id: 'w1' }, [])).toBe('w1');
  });
  it('keeps the anchor when the foreign session is a tab in its layout', () => {
    expect(resolveLayoutWorkspaceId('w1', child, ['s1', 'c1'])).toBe('w1');
    expect(resolveLayoutWorkspaceId('w1', child, new Set(['c1']))).toBe('w1');
  });
  it('follows the session workspace when it is not in the layout', () => {
    expect(resolveLayoutWorkspaceId('w1', child, ['s1'])).toBe('w2');
  });
  it('falls back to the session workspace without an anchor', () => {
    expect(resolveLayoutWorkspaceId(null, child, [])).toBe('w2');
    expect(resolveLayoutWorkspaceId(null, null, [])).toBeNull();
  });
});
