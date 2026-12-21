/** Monotonic request-id and mount guard for async tab loaders so stale responses
 * and post-unmount state updates are ignored. */
export interface LatestRequestGuard {
  /** Start a new request and return its monotonic id. */
  next: () => number;
  /** True only while mounted and `id` is still the latest request. */
  isCurrent: (id: number) => boolean;
  /** Invalidate any in-flight request without unmounting. */
  invalidate: () => void;
  /** Mark unmounted (all future `isCurrent` checks return false). */
  unmount: () => void;
  /** True while mounted. */
  isMounted: () => boolean;
}

export function createLatestRequestGuard(): LatestRequestGuard {
  let latestId = 0;
  let mounted = true;
  return {
    next() {
      latestId += 1;
      return latestId;
    },
    isCurrent(id: number) {
      return mounted && id === latestId;
    },
    invalidate() {
      latestId += 1;
    },
    unmount() {
      mounted = false;
    },
    isMounted() {
      return mounted;
    },
  };
}
