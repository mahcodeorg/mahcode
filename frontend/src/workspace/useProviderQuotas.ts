// Quota meters for the status bar: asks every provider's quota endpoint and
// keeps only those that answer with an available snapshot.

import { useMemo } from 'react';
import type { ApiClient } from '../api/http';
import type { AntigravityQuotaSnapshot } from '../api/types';
import { QUOTA_PROVIDERS, quotaMeter, type QuotaMeter } from '../components/shell/quotaMeter';
import type { QuotaProvider } from '../session/quotaModel';
import { usePolled } from './useStatusPolling';

type Snapshots = Partial<Record<QuotaProvider, AntigravityQuotaSnapshot>>;

async function loadAll(api: ApiClient): Promise<Snapshots> {
  const calls: Record<QuotaProvider, () => Promise<AntigravityQuotaSnapshot>> = {
    antigravity: () => api.getAntigravityQuota(),
    claude: () => api.getClaudeQuota(),
    codex: () => api.getCodexQuota(),
    opencode: () => api.getOpenCodeQuota('opencode-go'),
  };
  const out: Snapshots = {};
  await Promise.all(
    QUOTA_PROVIDERS.map(async (provider) => {
      try {
        out[provider] = await calls[provider]();
      } catch {
        /* endpoint missing or provider not configured: hidden */
      }
    }),
  );
  return out;
}

export function useProviderQuotas(api: ApiClient, enabled = true): QuotaMeter[] {
  const snapshots = usePolled(
    () => (enabled ? loadAll(api) : Promise.resolve<Snapshots>({})),
    [api, enabled],
  );
  return useMemo(
    () => (enabled ? QUOTA_PROVIDERS.flatMap((p) => quotaMeter(p, snapshots?.[p]) ?? []) : []),
    [enabled, snapshots],
  );
}
