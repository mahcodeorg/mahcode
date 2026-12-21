import { useEffect, useState } from 'react';
import type { ApiClient } from '../../../api/http';
import type { HostInfo } from '../../../api/workspaces';
import { getHost } from '../../../api/workspacesHttp';
import { SectionHeader, SettingRow, SettingsGroup } from '../SettingsParts';

export function AboutSection({ api, version }: { api?: ApiClient; version: string }) {
  const [host, setHost] = useState<HostInfo | null>(null);
  useEffect(() => {
    if (!api) return;
    getHost(api.workspaceClient()).then(setHost, () => setHost(null));
  }, [api]);
  const value = (text: string) => <span className="font-mono text-xs text-muted">{text}</span>;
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
    </div>
  );
}
