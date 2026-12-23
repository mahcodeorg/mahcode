import { useNow } from '../../../lib/useNow';
import { Smartphone, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import type { ApiClient, RelayStatus } from '../../../api/http';
import type { RelayDevice } from '../../../api/types';
import { relativeTime } from '../../../lib/format';
import { IconButton, Spinner } from '../../ui/primitives';
import { Notice, SectionHeader, SettingRow, SettingsGroup } from '../SettingsParts';

/** Wire timestamps may be RFC 3339 text or Unix seconds. */
export function toIso(value: string | number | null | undefined): string | null {
  if (value === null || value === undefined) return null;
  return typeof value === 'number' ? new Date(value * 1000).toISOString() : value;
}

const STATE_LABEL: Record<RelayStatus['state'], string> = {
  disabled: 'Not configured',
  connecting: 'Connecting',
  online: 'Online',
  offline: 'Offline',
  credential_rejected: 'Credentials rejected',
};

export function DevicesSection({ api }: { api?: ApiClient }) {
  const now = useNow();
  const [devices, setDevices] = useState<RelayDevice[] | null>(null);
  const [status, setStatus] = useState<RelayStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [revoking, setRevoking] = useState<string | null>(null);

  const load = useCallback(async () => {
    if (!api) return;
    setError(null);
    const [list, relay] = await Promise.allSettled([api.listRelayDevices(), api.getRelayStatus()]);
    if (list.status === 'fulfilled') setDevices(list.value);
    else setError((list.reason as Error).message);
    if (relay.status === 'fulfilled') setStatus(relay.value);
  }, [api]);

  useEffect(() => {
    void load();
  }, [load]);

  const revoke = async (device: RelayDevice) => {
    if (!api) return;
    const prompt = device.current
      ? 'Revoke this device? It loses access immediately and must be paired again.'
      : `Revoke "${device.name}" (${device.fingerprint})? It loses access immediately.`;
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
    <div className="space-y-6">
      <SectionHeader title="Devices & relay" description="The relay link of this daemon and the devices paired to it." />
      {status && (
        <SettingsGroup title="Relay">
          <SettingRow title="Status" hint={status.last_error ?? undefined}>
            <span className="text-xs text-muted">{STATE_LABEL[status.state] ?? status.state}</span>
          </SettingRow>
          {status.relay_url && (
            <SettingRow title="Relay URL">
              <span className="truncate font-mono text-xs text-muted">{status.relay_url}</span>
            </SettingRow>
          )}
          {status.machine_name && (
            <SettingRow title="Machine name">
              <span className="text-xs text-muted">{status.machine_name}</span>
            </SettingRow>
          )}
        </SettingsGroup>
      )}
      {error && <Notice tone="danger">{error}</Notice>}
      <SettingsGroup title="Paired devices">
        {devices === null && !error && (
          <div className="flex items-center gap-2 p-3.5 text-xs text-muted">
            <Spinner className="h-3.5 w-3.5" /> Loading…
          </div>
        )}
        {devices?.length === 0 && <div className="p-3.5 text-xs text-muted">No devices are paired.</div>}
        {devices?.map((device) => (
          <div key={device.id} className="flex items-center justify-between gap-3 px-3.5 py-2.5">
            <div className="flex min-w-0 items-center gap-2.5">
              <Smartphone className="h-4 w-4 shrink-0 text-muted" aria-hidden />
              <div className="min-w-0">
                <div className="truncate text-sm text-fg">
                  {device.name}
                  {device.current && <span className="ml-2 rounded-md bg-accent/15 px-1.5 py-0.5 text-[11px] text-accent">this device</span>}
                </div>
                <div className="truncate text-[11px] text-muted">
                  {device.platform} · {device.fingerprint}
                  {toIso(device.last_seen_at) ? ` · seen ${relativeTime(toIso(device.last_seen_at), now)}` : ''}
                </div>
              </div>
            </div>
            <IconButton label={`Revoke ${device.name}`} className="hover:text-danger" disabled={revoking === device.id} onClick={() => void revoke(device)}>
              <Trash2 className="h-4 w-4" aria-hidden />
            </IconButton>
          </div>
        ))}
      </SettingsGroup>
    </div>
  );
}
