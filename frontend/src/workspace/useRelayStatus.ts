import type { ApiClient, RelayStatus } from '../api/http';
import { usePolled } from './useStatusPolling';

/** Relay link state of the active daemon, or `null` when no relay is configured / unknown. */
export function useRelayStatus(api: ApiClient): RelayStatus | null {
  const status = usePolled(() => api.getRelayStatus(), [api], 60_000);
  return status && status.state !== 'disabled' ? status : null;
}
