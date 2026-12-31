import { Search } from 'lucide-react';
import { useMemo, useState, type KeyboardEvent } from 'react';
import type { ApiClient } from '../../api/http';
import type { ModelInfo, ProjectRecord } from '../../api/types';
import type { ConnectionState, MahcodeSocket } from '../../api/ws';
import { usePushAvailable } from '../../push/availability';
import type { ServerConfig } from '../../store/servers';
import { QuotaTab } from './quota/QuotaTab';
import { AboutSection } from './sections/AboutSection';
import { AppearanceSection } from './sections/AppearanceSection';
import { AutomationsSection } from './sections/AutomationsSection';
import { DevicesSection } from './sections/DevicesSection';
import { GeneralSection } from './sections/GeneralSection';
import { KeyboardSection } from './sections/KeyboardSection';
import { McpSection } from './sections/McpSection';
import { ModelsSection } from './sections/ModelsSection';
import { NotificationsSection } from './sections/NotificationsSection';
import { UtilityModelsSection } from './sections/UtilityModelsSection';
import { PermissionsSection } from './sections/PermissionsSection';
import { ServerSection } from './sections/ServerSection';
import { SpeechRecognitionSection } from './sections/SpeechRecognitionSection';
import { TelegramSection } from './sections/TelegramSection';
import { SettingsShell, type SettingsNavGroup } from './SettingsShell';
import { filterNav, platformNav, stepSection, type SettingsSectionId } from './settingsNav';
import type { UiPrefsAccess } from './settingsTypes';
import { useSettingsSection } from './useSettingsSection';

export interface SettingsDialogProps {
  server: ServerConfig;
  version: string;
  connection: ConnectionState;
  onClose: () => void;
  onManageServers: () => void;
  api?: ApiClient;
  socket?: MahcodeSocket;
  models?: ModelInfo[];
  projects?: ProjectRecord[];
  /** Daemon-synced UI prefs (sidebar, panels, status bar). */
  ui?: UiPrefsAccess;
  /** Session whose workspace MCP servers are listed. */
  activeSessionId?: string | null;
  onOpenAutomations?: () => void;
  initialSection?: SettingsSectionId;
}

/** Full-window settings module: grouped left nav, one scrolling content column. */
export function SettingsDialog(props: SettingsDialogProps) {
  const { server, version, connection, onClose, onManageServers, api, models, ui } = props;
  const [section, setSection] = useSettingsSection(props.initialSection);
  const [query, setQuery] = useState('');
  const pushAvailable = usePushAvailable();
  const filteredGroups = useMemo(() => filterNav(query, platformNav(pushAvailable)), [query, pushAvailable]);
  const shellGroups = useMemo<SettingsNavGroup<SettingsSectionId>[]>(
    () => filteredGroups.map((group) => ({ heading: group.heading, items: group.sections })),
    [filteredGroups],
  );

  const onNavKey = (event: KeyboardEvent<HTMLElement>) => {
    if (event.target instanceof HTMLInputElement) return;
    const delta = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
    if (!delta) return;
    event.preventDefault();
    setSection(stepSection(section, delta, filteredGroups.flatMap((g) => g.sections)));
  };

  const content = (() => {
    switch (section) {
      case 'general':
        return <GeneralSection ui={ui} />;
      case 'appearance':
        return <AppearanceSection ui={ui} />;
      case 'notifications':
        return <NotificationsSection server={server} />;
      case 'keyboard':
        return <KeyboardSection />;
      case 'models':
        return <ModelsSection models={models} />;
      case 'utility':
        return <UtilityModelsSection api={api} models={models} />;
      case 'permissions':
        return <PermissionsSection />;
      case 'automations':
        return (
          <AutomationsSection
            onOpen={
              props.onOpenAutomations &&
              (() => {
                onClose();
                props.onOpenAutomations?.();
              })
            }
          />
        );
      case 'mcp':
        return <McpSection api={api} sessionId={props.activeSessionId} />;
      case 'speech':
        return <SpeechRecognitionSection api={api} />;
      case 'telegram':
        return <TelegramSection api={api} />;
      case 'server':
        return (
          <ServerSection
            server={server}
            version={version}
            connection={connection}
            onManageServers={() => {
              onClose();
              onManageServers();
            }}
          />
        );
      case 'devices':
        return <DevicesSection api={api} />;
      case 'quota':
        return <QuotaTab api={api} socket={props.socket} models={models} ui={ui} />;
      case 'about':
        return <AboutSection api={api} version={version} />;
    }
  })();

  return (
    <SettingsShell
      ariaLabel="Settings"
      header={<span className="text-sm font-semibold tracking-tight text-fg">Settings</span>}
      groups={shellGroups}
      activeId={section}
      onSelect={setSection}
      onClose={onClose}
      onNavKeyDown={onNavKey}
      showEyebrow
      emptyNav={<div className="px-3 py-2 text-xs text-muted">No matching settings.</div>}
      sidebarTop={
        <div className="relative">
          <Search
            className="pointer-events-none absolute inset-y-0 left-2.5 my-auto h-3.5 w-3.5 text-muted"
            aria-hidden
          />
          <input
            type="search"
            aria-label="Filter settings"
            placeholder="Filter…"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            className="min-h-[34px] w-full rounded-xl bg-fg/[0.05] pr-2.5 pl-8 text-xs text-fg ring-1 ring-transparent transition-colors placeholder:text-faint focus:bg-fg/[0.07] focus:ring-accent/40 focus:outline-none"
          />
        </div>
      }
    >
      {content}
    </SettingsShell>
  );
}
