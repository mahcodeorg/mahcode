import { useEffect, useState } from 'react';
import type { ApiClient } from '../../../api/http';
import { getUpdateStatus, setUpdateCheck, type UpdateStatus } from '../../../api/updates';
import type { HostInfo } from '../../../api/workspaces';
import { getHost } from '../../../api/workspacesHttp';
import { Switch } from '../../ui/Switch';
import { SectionHeader, SettingRow, SettingsGroup } from '../SettingsParts';

const value = (text: string) => <span className="font-mono text-xs text-muted">{text}</span>;

export function UpdatesGroup({ updates, onToggle }: { updates: UpdateStatus; onToggle: (enabled: boolean) => void }) {
  return (
    <SettingsGroup title="Updates">
      {updates.available && (
        <SettingRow title={`mahcode ${updates.available} is available`} hint="Run this on the host:">
          <code className="select-all font-mono text-xs break-all text-fg">{updates.command}</code>
        </SettingRow>
      )}
      <SettingRow title="Check for updates" hint="Once a day, ask GitHub for the latest release. Nothing else is sent.">
        <Switch label="Check for updates" checked={updates.enabled} onChange={onToggle} />
      </SettingRow>
    </SettingsGroup>
  );
}

export function AboutSection({ api, version }: { api?: ApiClient; version: string }) {
  const [host, setHost] = useState<HostInfo | null>(null);
  const [updates, setUpdates] = useState<UpdateStatus | null>(null);
  useEffect(() => {
    if (!api) return;
    getHost(api.workspaceClient()).then(setHost, () => setHost(null));
    // A daemon older than this page has no such route: show nothing.
    getUpdateStatus(api.workspaceClient()).then(setUpdates, () => setUpdates(null));
  }, [api]);
  const toggle = (enabled: boolean) => {
    if (api) setUpdateCheck(api.workspaceClient(), enabled).then(setUpdates, () => {});
  };
  return (
    <div className="space-y-6">
      <SectionHeader title="About" description="Version and host information for the connected daemon." />
      <SettingsGroup title="mahcode">
        <SettingRow title="Daemon version">{value(host?.version ?? (version || 'unknown'))}</SettingRow>
        {host && (
          <>
            <SettingRow title="Host">{value(host.hostname)}</SettingRow>
            <SettingRow title="Platform">{value(host.platform)}</SettingRow>
            <SettingRow title="Connection">{value(host.is_local_request ? 'local (loopback)' : 'remote')}</SettingRow>
            <SettingRow title="Host id">{value(host.id)}</SettingRow>
          </>
        )}
      </SettingsGroup>
      {updates?.command && <UpdatesGroup updates={updates} onToggle={toggle} />}
    </div>
  );
}
