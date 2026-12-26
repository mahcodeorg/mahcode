import { vi } from 'vitest';

/** happy-dom does not move the URL on `back()`; this does, in a browser's event order. */
export function fakeHistory() {
  const stack: { state: unknown; url: string }[] = [{ state: null, url: window.location.href }];
  let index = 0;
  const absolute = (url?: string | URL | null) => (url ? new URL(url, stack[index]!.url).href : stack[index]!.url);
  // The URL is only pretended: happy-dom fires `hashchange` on writes, browsers do not.
  vi.spyOn(window.location, 'hash', 'get').mockImplementation(() => new URL(stack[index]!.url).hash);
  const go = (delta: number) => {
    window.setTimeout(() => {
      if (!stack[index + delta]) return;
      const before = window.location.hash;
      index += delta;
      // Decided by the two entries, whatever a `popstate` listener writes next.
      const changed = window.location.hash !== before;
      window.dispatchEvent(new PopStateEvent('popstate', { state: stack[index]!.state }));
      if (changed) window.setTimeout(() => window.dispatchEvent(new Event('hashchange')), 0);
    }, 0);
  };
  const fake = {
    get state() {
      return stack[index]!.state;
    },
    get length() {
      return stack.length;
    },
    pushState(state: unknown, _title: string, url?: string) {
      stack.splice(index + 1, stack.length, { state, url: absolute(url) });
      index += 1;
    },
    replaceState(state: unknown, _title: string, url?: string) {
      stack[index] = { state, url: absolute(url) };
    },
    back: () => go(-1),
  };
  vi.spyOn(window, 'history', 'get').mockReturnValue(fake as unknown as History);
  return {
    back: fake.back,
    /** Entries behind and including the current one. */
    depth: () => index + 1,
    hashes: () => stack.slice(0, index + 1).map((e) => new URL(e.url).hash),
  };
}

export const settled = () => new Promise((resolve) => setTimeout(resolve, 30));
