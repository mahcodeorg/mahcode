import * as React from 'react';

const SENTINEL = Symbol.for('react.memo_cache_sentinel');

type ReactInternals = {
  H: { useMemoCache?: (size: number) => unknown[] } | null;
};

/**
 * Invoke a hook-free React component directly in a Node unit test when
 * `babel-plugin-react-compiler` is active.
 *
 * The compiler inserts a call to `react/compiler-runtime`'s `c(size)`, which
 * reads `dispatcher.useMemoCache` from React's internal dispatcher (`H`).
 * During a real render (including `renderToStaticMarkup`), React installs its
 * own dispatcher. Direct function calls in Node tests run with `H === null`,
 * so we temporarily supply a fresh `useMemoCache` array for the single call.
 */
export function callComponent<P, R>(fn: (props: P) => R, props: P): R {
  const internals = (
    React as unknown as {
      __CLIENT_INTERNALS_DO_NOT_USE_OR_WARN_USERS_THEY_CANNOT_UPGRADE?: ReactInternals;
    }
  ).__CLIENT_INTERNALS_DO_NOT_USE_OR_WARN_USERS_THEY_CANNOT_UPGRADE;
  if (!internals) return fn(props);
  const prev = internals.H;
  internals.H = {
    ...(prev ?? {}),
    useMemoCache: (size: number) => new Array(size).fill(SENTINEL),
  };
  try {
    return fn(props);
  } finally {
    internals.H = prev;
  }
}
