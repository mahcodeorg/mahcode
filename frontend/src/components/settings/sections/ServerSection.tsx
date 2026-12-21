import { Server } from 'lucide-react';
import type { ConnectionState } from '../../../api/ws';
import { isRelayServer, type ServerConfig } from '../../../store/servers';
import { ConnectionKindBadge, StatusDot } from '../../layout/sidebar/ServerTabs';
import { Button } from '../../ui/primitives';
import { SectionHeader, SettingsGroup } from '../SettingsParts';

function statusFor(connection: ConnectionState) {
  if (connection === 'open') return 'connected' as const;
  if (connection === 'connecting') return 'connecting' as const;
  return 'error' as const;
}

export function ServerSection({
  server,
  version,
  connection,
  onManageServers,
}: {
  server: ServerConfig;
  version: string;
  connection: ConnectionState;
  onManageServers: () => void;
}) {
  const relayed = isRelayServer(server);
  return (
    <div className="space-y-6">
      <SectionHeader title="Server" description="Inspect the active daemon or switch to another machine." />
      <SettingsGroup title="Connected daemon">
        <div className="flex flex-col gap-3 p-3.5 sm:flex-row sm:items-center sm:justify-between">
          <div className="flex min-w-0 items-center gap-2.5">
            <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-raised text-muted">
              <Server className="h-4 w-4" aria-hidden />
            </div>
            <div className="min-w-0">
              <div className="flex items-center gap-2 text-sm font-medium text-fg">
                <StatusDot status={statusFor(connection)} />
                <span className="truncate">{server.name}</span>
                <ConnectionKindBadge relay={relayed} />
              </div>
              <div className="truncate font-mono text-xs text-muted">
                {relayed ? server.relay?.relayUrl : server.baseUrl}
                {version ? ` · v${version}` : ''}
              </div>
            </div>
          </div>
          <Button variant="secondary" onClick={onManageServers}>
            Manage servers
          </Button>
        </div>
      </SettingsGroup>
    </div>
  );
}
