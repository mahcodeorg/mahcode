import { Server } from 'lucide-react';
import type { ConnectionState } from '../../api/ws';
import { isRelayServer, type ServerConfig } from '../../store/servers';
import { updateAppSettings, useAppSettings, type FontSizePreference, type ThemePreference } from '../../store/appSettings';
import { ConnectionKindBadge, StatusDot } from '../layout/sidebar/ServerTabs';
import { Button } from '../ui/primitives';
import { Segmented } from '../ui/Segmented';
import { Sheet } from '../ui/Sheet';
import { Switch } from '../ui/Switch';

const THEME_OPTIONS: { id: ThemePreference; label: string }[] = [
  { id: 'system', label: 'System' },
  { id: 'light', label: 'Light' },
  { id: 'dark', label: 'Dark' },
];

const FONT_SIZE_OPTIONS: { id: FontSizePreference; label: string }[] = [
  { id: 'compact', label: 'Compact' },
  { id: 'default', label: 'Default' },
  { id: 'large', label: 'Large' },
];

function statusFor(connection: ConnectionState) {
  if (connection === 'open') return 'connected' as const;
  if (connection === 'connecting') return 'connecting' as const;
  return 'error' as const;
}

export function SettingsDialog({
  server,
  version,
  connection,
  onClose,
  onManageServers,
}: {
  server: ServerConfig;
  version: string;
  connection: ConnectionState;
  onClose: () => void;
  onManageServers: () => void;
}) {
  const settings = useAppSettings();
  const relayed = isRelayServer(server);

  return (
    <Sheet
      title="Settings"
      onClose={onClose}
      footer={
        <div className="flex justify-end">
          <Button variant="primary" onClick={onClose}>
            Done
          </Button>
        </div>
      }
    >
      <div className="space-y-6">
        <section aria-labelledby="settings-appearance" className="space-y-3">
          <h3 id="settings-appearance" className="text-xs font-semibold uppercase tracking-wider text-muted">
            Appearance
          </h3>

          <div className="flex flex-col gap-2 rounded-xl border border-border bg-bg/40 p-3 sm:flex-row sm:items-center sm:justify-between">
            <div>
              <div className="text-sm font-medium text-fg">Theme</div>
              <div className="text-xs text-muted">Follow your OS or pin light or dark.</div>
            </div>
            <Segmented
              label="Theme"
              options={THEME_OPTIONS}
              value={settings.theme}
              onChange={(theme) => updateAppSettings({ theme })}
            />
          </div>

          <div className="flex flex-col gap-2 rounded-xl border border-border bg-bg/40 p-3 sm:flex-row sm:items-center sm:justify-between">
            <div>
              <div className="text-sm font-medium text-fg">Text size</div>
              <div className="text-xs text-muted">Adjusts interface and transcript scale.</div>
            </div>
            <Segmented
              label="Text size"
              options={FONT_SIZE_OPTIONS}
              value={settings.fontSize}
              onChange={(fontSize) => updateAppSettings({ fontSize })}
            />
          </div>
        </section>

        <section aria-labelledby="settings-composer" className="space-y-3">
          <h3 id="settings-composer" className="text-xs font-semibold uppercase tracking-wider text-muted">
            Composer
          </h3>

          <div className="flex items-center justify-between gap-3 rounded-xl border border-border bg-bg/40 p-3">
            <div className="min-w-0">
              <div className="text-sm font-medium text-fg">Send on Enter</div>
              <div className="text-xs text-muted">
                {settings.sendOnEnter
                  ? 'Press Enter to send, Shift+Enter for a new line.'
                  : 'Press Enter for a new line, Cmd/Ctrl+Enter to send.'}
              </div>
            </div>
            <Switch
              label="Send on Enter"
              checked={settings.sendOnEnter}
              onChange={(sendOnEnter) => updateAppSettings({ sendOnEnter })}
            />
          </div>
        </section>

        <section aria-labelledby="settings-daemon" className="space-y-3">
          <h3 id="settings-daemon" className="text-xs font-semibold uppercase tracking-wider text-muted">
            Connected daemon
          </h3>

          <div className="flex items-center justify-between gap-3 rounded-xl border border-border bg-bg/40 p-3">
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
            <Button
              variant="secondary"
              onClick={() => {
                onClose();
                onManageServers();
              }}
            >
              Manage servers
            </Button>
          </div>
        </section>
      </div>
    </Sheet>
  );
}
