import { describe, expect, it } from 'vitest';
import { MAX_UNCHANGED_AUTO_FILL_PAGES, shouldAutoFill, shouldTrim } from './transcriptPaging';

const base = {
  loaded: true,
  hasMoreHistory: true,
  loadingOlder: false,
  scrollHeight: 300,
  clientHeight: 800,
  lastRequestedHeight: -1,
  unchangedPages: 0,
};

describe('shouldAutoFill', () => {
  it('fires for a short transcript and retries unchanged-height pages up to the cap', () => {
    expect(shouldAutoFill(base)).toBe(true);
    for (let i = 0; i < MAX_UNCHANGED_AUTO_FILL_PAGES; i += 1) {
      expect(shouldAutoFill({ ...base, lastRequestedHeight: 300, unchangedPages: i })).toBe(true);
    }
    expect(
      shouldAutoFill({ ...base, lastRequestedHeight: 300, unchangedPages: MAX_UNCHANGED_AUTO_FILL_PAGES }),
    ).toBe(false);
  });
  it('fires again when content grows, even if the unchanged-height cap was reached', () => {
    expect(
      shouldAutoFill({
        ...base,
        scrollHeight: 400,
        lastRequestedHeight: 300,
        unchangedPages: MAX_UNCHANGED_AUTO_FILL_PAGES,
      }),
    ).toBe(true);
  });
  it('prepares a few viewports, so a first flick does not outrun the request', () => {
    expect(shouldAutoFill({ ...base, scrollHeight: 2000 })).toBe(true);
  });
  it('does nothing while loading, without more history, or with enough history above', () => {
    expect(shouldAutoFill({ ...base, loadingOlder: true })).toBe(false);
    expect(shouldAutoFill({ ...base, hasMoreHistory: false })).toBe(false);
    expect(shouldAutoFill({ ...base, scrollHeight: 2400 })).toBe(false);
  });
});

describe('shouldTrim', () => {
  const t = {
    wasNearBottom: false,
    nearBottom: true,
    loadingOlder: false,
    itemCount: 100,
    scrollHeight: 5000,
    clientHeight: 800,
  };
  it('trims only when returning to the bottom from scrolled away on a long, overflowing transcript', () => {
    expect(shouldTrim(t)).toBe(true);
  });
  it('does not trim when already near the bottom (programmatic scroll, auto-fill, expanding a turn)', () => {
    expect(shouldTrim({ ...t, wasNearBottom: true })).toBe(false);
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
