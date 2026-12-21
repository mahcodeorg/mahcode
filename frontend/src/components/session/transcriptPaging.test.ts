import { describe, expect, it } from 'vitest';
import { shouldAutoFill, shouldTrim } from './transcriptPaging';

const base = { loaded: true, hasMoreHistory: true, loadingOlder: false, scrollHeight: 300, clientHeight: 800, lastRequestedHeight: -1 };

describe('shouldAutoFill', () => {
  it('fires for a short transcript, then stops when the page did not grow the content', () => {
    expect(shouldAutoFill(base)).toBe(true);
    expect(shouldAutoFill({ ...base, lastRequestedHeight: 300 })).toBe(false);
  });
  it('fires again only when the content grew since the last request', () => {
    expect(shouldAutoFill({ ...base, scrollHeight: 400, lastRequestedHeight: 300 })).toBe(true);
  });
  it('does nothing while loading, without more history, or when content fills the viewport', () => {
    expect(shouldAutoFill({ ...base, loadingOlder: true })).toBe(false);
    expect(shouldAutoFill({ ...base, hasMoreHistory: false })).toBe(false);
    expect(shouldAutoFill({ ...base, scrollHeight: 2000 })).toBe(false);
  });
});

describe('shouldTrim', () => {
  const t = { nearBottom: true, loadingOlder: false, itemCount: 100, scrollHeight: 5000, clientHeight: 800 };
  it('trims a long, overflowing transcript at the bottom', () => {
    expect(shouldTrim(t)).toBe(true);
  });
  it('never trims while an older page is loading', () => {
    expect(shouldTrim({ ...t, loadingOlder: true })).toBe(false);
  });
  it('does not trim when content does not really overflow (no trim/load cycle)', () => {
    expect(shouldTrim({ ...t, scrollHeight: 900 })).toBe(false);
  });
  it('does not trim when not at the bottom or when short', () => {
    expect(shouldTrim({ ...t, nearBottom: false })).toBe(false);
    expect(shouldTrim({ ...t, itemCount: 60 })).toBe(false);
  });
});
