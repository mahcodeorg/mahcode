import { clsx } from 'clsx';
import { Search, X } from 'lucide-react';
import { useEffect, useMemo, useState, type KeyboardEvent } from 'react';
import { createPortal } from 'react-dom';
import type { ApiClient } from '../../api/http';
import type { ModelInfo, ProjectRecord } from '../../api/types';
import type { ConnectionState, MahcodeSocket } from '../../api/ws';
import type { ServerConfig } from '../../store/servers';
import { IconButton } from '../ui/primitives';
import { QuotaTab } from './quota/QuotaTab';
import { AboutSection } from './sections/AboutSection';
import { AppearanceSection } from './sections/AppearanceSection';
import { AutomationsSection } from './sections/AutomationsSection';
import { DevicesSection } from './sections/DevicesSection';
import { GeneralSection } from './sections/GeneralSection';
import { KeyboardSection } from './sections/KeyboardSection';
import { McpSection } from './sections/McpSection';
import { ModelsSection } from './sections/ModelsSection';
import { PermissionsSection } from './sections/PermissionsSection';
import { ServerSection } from './sections/ServerSection';
import { filterNav, SETTINGS_NAV, stepSection, type SettingsSectionId } from './settingsNav';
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
  const groups = useMemo(() => filterNav(query), [query]);
  const activeMeta = useMemo(() => {
    for (const group of SETTINGS_NAV) {
      const def = group.sections.find((s) => s.id === section);
      if (def) return { group: group.heading, def };
    }
    return null;
  }, [section]);

  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (event.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

  const onNavKey = (event: KeyboardEvent<HTMLElement>) => {
    if (event.target instanceof HTMLInputElement) return;
    const delta = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
    if (!delta) return;
    event.preventDefault();
    setSection(stepSection(section, delta, groups.flatMap((g) => g.sections)));
  };

  const content = (() => {
    switch (section) {
      case 'general':
        return <GeneralSection ui={ui} />;
      case 'appearance':
        return <AppearanceSection ui={ui} />;
      case 'keyboard':
        return <KeyboardSection />;
      case 'models':
        return <ModelsSection api={api} models={models} />;
      case 'permissions':
        return <PermissionsSection />;
      case 'automations':
        return <AutomationsSection onOpen={props.onOpenAutomations && (() => { onClose(); props.onOpenAutomations?.(); })} />;
      case 'mcp':
        return <McpSection api={api} sessionId={props.activeSessionId} />;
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
        return <QuotaTab api={api} models={models} />;
      case 'about':
        return <AboutSection api={api} version={version} />;
    }
  })();

  const body = (
    <div className="fixed inset-0 z-modal flex items-center justify-center sm:p-6 lg:p-10" role="dialog" aria-modal="true" aria-label="Settings">
      <button type="button" aria-label="Close dialog" className="absolute inset-0 hidden cursor-default bg-black/55 backdrop-blur-sm sm:block" onClick={onClose} />
      <div className="relative flex h-full w-full flex-col overflow-hidden bg-panel shadow-2xl ring-1 ring-fg/[0.08] sm:h-[min(780px,86vh)] sm:max-w-[1040px] sm:rounded-2xl md:flex-row">
        <aside className="flex shrink-0 flex-col border-b border-fg/[0.06] bg-fg/[0.02] md:w-60 md:border-r md:border-b-0" onKeyDown={onNavKey}>
          <div className="flex items-center justify-between gap-2 px-4 pt-4 pb-2.5">
            <span className="text-sm font-semibold tracking-tight text-fg">Settings</span>
            <IconButton label="Close settings" onClick={onClose} className="md:hidden">
              <X className="h-4 w-4" />
            </IconButton>
          </div>
          <div className="hidden px-3 pb-2.5 md:block">
            <div className="relative">
              <Search className="pointer-events-none absolute inset-y-0 left-2.5 my-auto h-3.5 w-3.5 text-muted" aria-hidden />
              <input
                type="search"
                aria-label="Filter settings"
                placeholder="Filter…"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                className="min-h-[34px] w-full rounded-xl bg-fg/[0.05] pr-2.5 pl-8 text-xs text-fg ring-1 ring-transparent transition-colors placeholder:text-faint focus:bg-fg/[0.07] focus:ring-accent/40 focus:outline-none"
              />
            </div>
          </div>
          <nav aria-label="Settings sections" className="scroll-thin flex gap-1 overflow-x-auto px-2 pb-2 md:flex-1 md:flex-col md:gap-0 md:overflow-y-auto md:overflow-x-visible md:pb-3">
            {groups.map((group) => (
              <div key={group.heading} className="flex gap-1 md:mt-2.5 md:flex-col md:gap-0.5">
                <div className="hidden px-3 pt-1 pb-1 text-[10.5px] font-semibold tracking-[0.06em] text-faint uppercase md:block">{group.heading}</div>
                {group.sections.map((item) => {
                  const Icon = item.icon;
                  const active = section === item.id;
                  return (
                    <button
                      key={item.id}
                      type="button"
                      onClick={() => setSection(item.id)}
                      aria-current={active ? 'page' : undefined}
                      className={clsx(
                        'group relative flex shrink-0 items-center gap-2.5 rounded-lg px-2.5 py-1.5 text-left text-[13px] transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/60',
                        active
                          ? 'bg-fg/[0.08] font-medium text-fg ring-1 ring-fg/[0.06]'
                          : 'text-muted hover:bg-fg/[0.04] hover:text-fg',
                      )}
                    >
                      {active ? (
                        <span
                          aria-hidden="true"
                          className="absolute top-1/2 left-0 hidden h-4 w-[2px] -translate-y-1/2 rounded-r-full bg-accent md:block"
                        />
                      ) : null}
                      <span
                        aria-hidden="true"
                        className={clsx(
                          'flex h-6 w-6 shrink-0 items-center justify-center rounded-md transition-all duration-150',
                          item.iconClass,
                          active ? 'ring-1 shadow-xs' : 'opacity-90 group-hover:opacity-100 group-hover:ring-1',
                        )}
                      >
                        <Icon className="h-3.5 w-3.5" strokeWidth={active ? 2.1 : 1.8} />
                      </span>
                      <span className="truncate">{item.label}</span>
                    </button>
                  );
                })}
              </div>
            ))}
            {groups.length === 0 && <div className="px-3 py-2 text-xs text-muted">No matching settings.</div>}
          </nav>
        </aside>

        <div className="relative flex min-h-0 min-w-0 flex-1 flex-col">
          <button
            type="button"
            aria-label="Close"
            onClick={onClose}
            title="Close (Esc)"
            className="absolute top-4 right-4 z-10 hidden h-8 w-8 items-center justify-center rounded-full bg-fg/[0.05] text-muted transition-colors hover:bg-fg/[0.1] hover:text-fg md:inline-flex"
          >
            <X className="h-4 w-4" />
          </button>
          <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-5 py-6 md:px-10 md:py-8" data-settings-scroll data-section={section}>
            <div key={section} className="settings-section-enter mx-auto w-full max-w-[760px]">
              {activeMeta && (
                <div className="mb-3 flex items-center gap-2 text-[11px] font-medium text-faint">
                  <span
                    aria-hidden="true"
                    className={clsx('flex h-5 w-5 shrink-0 items-center justify-center rounded-md ring-1', activeMeta.def.iconClass)}
                  >
                    <activeMeta.def.icon className="h-3 w-3" strokeWidth={2} />
                  </span>
                  <span className="tracking-[0.06em] uppercase">{activeMeta.group}</span>
                </div>
              )}
              {content}
            </div>
          </div>
        </div>
      </div>
    </div>
  );

  if (typeof document === 'undefined') return body;
  return createPortal(body, document.body);
}

