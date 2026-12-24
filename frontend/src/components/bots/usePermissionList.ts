// The permission switches as the daemon describes them for one model.

import { useEffect, useState } from 'react';
import { listBotPermissions, type PermissionInfo } from '../../api/bots';
import type { ApiClient } from '../../api/http';

export interface PermissionList {
  items: readonly PermissionInfo[];
  error: string | null;
}

/** Reloads when the model changes, since the engine notes depend on it. */
export function usePermissionList(
  api: ApiClient | undefined,
  model: string | null | undefined,
  enabled = true,
): PermissionList {
  const [list, setList] = useState<PermissionList>({ items: [], error: null });
  useEffect(() => {
    if (!enabled || !api) return;
    let active = true;
    listBotPermissions(api.workspaceClient(), model)
      .then((items) => {
        if (active) setList({ items: Array.isArray(items) ? items : [], error: null });
      })
      .catch((err: unknown) => {
        if (active) setList({ items: [], error: (err as Error).message || 'Could not load permissions' });
      });
    return () => {
      active = false;
    };
  }, [api, model, enabled]);
  return list;
}
