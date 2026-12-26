import { useEffect, useState } from 'react';
import type { ApiClient } from '../api/http';
import { getUtilityModels, type UtilityModels } from '../api/utilityModels';

/** The saved utility models; `null` until loaded or on an older daemon. */
export function useUtilityModels(api: ApiClient | undefined, active = true): UtilityModels | null {
  const [saved, setSaved] = useState<UtilityModels | null>(null);
  useEffect(() => {
    if (!active || typeof api?.workspaceClient !== 'function') return;
    let current = true;
    getUtilityModels(api.workspaceClient())
      .then((next) => {
        if (current) setSaved(next);
      })
      .catch(() => undefined);
    return () => {
      current = false;
    };
  }, [api, active]);
  return saved;
}
