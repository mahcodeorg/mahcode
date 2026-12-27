import { useEffect, useState } from 'react';
import type { ApiClient } from '../api/http';
import { serverOs } from './paths';

/** The server's system once known; `wanted` false asks nothing. */
export function useServerOs(api: Pick<ApiClient, 'health'> | undefined, wanted = true): string | null {
  const [os, setOs] = useState<string | null>(null);
  useEffect(() => {
    if (!api || !wanted) return;
    let alive = true;
    void serverOs(api).then((next) => alive && setOs(next));
    return () => {
      alive = false;
    };
  }, [api, wanted]);
  return os;
}
