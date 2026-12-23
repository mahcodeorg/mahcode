import { useNow } from '../../lib/useNow';
import { Smartphone, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import type { ApiClient } from '../../api/http';
import type { RelayDevice } from '../../api/types';
import { relativeTime } from '../../lib/format';
import { Button, IconButton, Spinner } from '../ui/primitives';
import { Sheet } from '../ui/Sheet';

/** Wire timestamps may be RFC 3339 text or Unix seconds. */
function toIso(value: string | number | null | undefined): string | null {
  if (value === null || value === undefined) return null;
  if (typeof value === 'number') return new Date(value * 1000).toISOString();
  return value;
}

/**
 * Devices paired with this machine through the relay (design §6.4, §8.4),
 * with revoke. Revoking takes effect on the daemon immediately.
 */
export function RelayDevices({ api, serverName, onClose }: { api: ApiClient; serverName: string; onClose: () => void }) {
  const now = useNow();
  const [devices, setDevices] = useState<RelayDevice[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [revoking, setRevoking] = useState<string | null>(null);

  const load = useCallback(async () => {
    setError(null);
    try {
      setDevices(await api.listRelayDevices());
    } catch (problem) {
      setError((problem as Error).message);
    }
  }, [api]);

  useEffect(() => {
    void load();
  }, [load]);

  const revoke = async (device: RelayDevice) => {
    const prompt = device.current
      ? `Revoke this device? It loses access to ${serverName} immediately and must be paired again.`
      : `Revoke "${device.name}" (${device.fingerprint})? It loses access to ${serverName} immediately.`;
    if (!window.confirm(prompt)) return;
    setRevoking(device.id);
    try {
      await api.revokeRelayDevice(device.id);
      setDevices((list) => list?.filter((d) => d.id !== device.id) ?? null);
    } catch (problem) {
      setError((problem as Error).message);
    } finally {
      setRevoking(null);
    }
  };

  return (
    <Sheet
      title="Paired devices"
      onClose={onClose}
      footer={
        <div className="flex justify-end">
          <Button variant="ghost" onClick={onClose}>
            Close
          </Button>
        </div>
      }
    >
      <p className="mb-3 text-sm text-muted">Devices that can reach {serverName} through the relay.</p>
      {error && (
        <div className="mb-3 flex items-center justify-between gap-2 rounded-lg border border-danger/30 bg-danger/5 px-3 py-2 text-sm text-danger">
          <span>{error}</span>
          <button type="button" className="font-medium underline" onClick={() => void load()}>
            Retry
          </button>
        </div>
      )}
      {devices === null && !error && (
        <div className="flex justify-center py-6 text-muted">
          <Spinner className="h-5 w-5" />
        </div>
      )}
      {devices?.length === 0 && <p className="py-6 text-center text-sm text-muted">No paired devices.</p>}
      {devices && devices.length > 0 && (
        <ul className="divide-y divide-border rounded-xl border border-border">
          {devices.map((device) => {
            const seen = relativeTime(toIso(device.last_seen_at), now);
            return (
              <li key={device.id} className="flex items-center gap-3 py-2 pl-4 pr-1">
                <Smartphone className="h-4 w-4 shrink-0 text-muted" />
                <div className="min-w-0 flex-1">
                  <p className="flex items-center gap-2 truncate text-sm font-medium">
                    <span className="truncate">{device.name}</span>
                    {device.current && (
                      <span className="shrink-0 rounded-full bg-accent/15 px-2 py-0.5 text-[11px] font-medium text-accent">this device</span>
                    )}
                  </p>
                  <p className="truncate font-mono text-xs text-muted">
                    {device.fingerprint} · {device.platform}
                    {seen ? ` · seen ${seen}` : ''}
                  </p>
                </div>
                <IconButton label={`Revoke ${device.name}`} onClick={() => void revoke(device)} disabled={revoking !== null}>
                  {revoking === device.id ? <Spinner /> : <Trash2 className="h-4 w-4" />}
                </IconButton>
              </li>
            );
          })}
        </ul>
      )}
    </Sheet>
  );
}
