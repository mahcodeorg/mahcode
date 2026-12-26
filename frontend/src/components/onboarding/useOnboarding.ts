import { useCallback, useEffect, useState } from 'react';
import { getOnboarding, saveOnboarding } from '../../api/onboarding';
import type { ApiClient } from '../../api/http';
import { useSetupRequests } from '../../lib/openSetup';

/**
 * Whether the first-launch flow is on screen. The daemon decides whether it
 * opens by itself; a daemon without the routes never opens it.
 */
export function useOnboarding(api: ApiClient, onRequested: () => void) {
  const [open, setOpen] = useState(false);
  const [supported, setSupported] = useState(false);

  useEffect(() => {
    let alive = true;
    const client = api.workspaceClient();
    getOnboarding(client)
      .then((progress) => {
        if (!alive || typeof progress?.show !== 'boolean') return;
        setSupported(true);
        if (!progress.show) return;
        setOpen(true);
        void saveOnboarding(client, 'started').catch(() => undefined);
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [api]);

  const start = useCallback(() => {
    onRequested();
    setOpen(true);
  }, [onRequested]);
  useSetupRequests(start);

  const close = useCallback(() => setOpen(false), []);
  return { open, supported, start, close };
}
