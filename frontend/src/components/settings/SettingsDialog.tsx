import { clsx } from 'clsx';
import { Brain, Monitor, Server, SlidersHorizontal, X } from 'lucide-react';
import { useEffect, useState, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import type { ApiClient } from '../../api/http';
import type { ModelInfo, ProjectRecord } from '../../api/types';
import type { ConnectionState, MahcodeSocket } from '../../api/ws';
import { isRelayServer, type ServerConfig } from '../../store/servers';
import { updateAppSettings, useAppSettings, type FontSizePreference, type ThemePreference } from '../../store/appSettings';
import { ConnectionKindBadge, StatusDot } from '../layout/sidebar/ServerTabs';
import { Button, IconButton } from '../ui/primitives';
import { Segmented } from '../ui/Segmented';
import { MemoryTab } from './memory/MemoryTab';

type SettingsTab = 'general' | 'appearance' | 'daemon' | 'memory';

const NAV_ITEMS: { id: SettingsTab; label: string; icon: ReactNode }[] = [
  { id: 'general', label: 'General', icon: <SlidersHorizontal className="h-4 w-4 shrink-0" aria-hidden /> },
  { id: 'appearance', label: 'Appearance', icon: <Monitor className="h-4 w-4 shrink-0" aria-hidden /> },
  { id: 'daemon', label: 'Daemon', icon: <Server className="h-4 w-4 shrink-0" aria-hidden /> },
  { id: 'memory', label: 'Memory', icon: <Brain className="h-4 w-4 shrink-0" aria-hidden /> },
];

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

const SEND_KEY_OPTIONS: { id: 'enter' | 'mod-enter'; label: string }[] = [
  { id: 'enter', label: 'Enter' },
  { id: 'mod-enter', label: 'Cmd+Enter' },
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
  api,
  socket,
  models,
  projects,
  onClose,
  onManageServers,
}: {
  server: ServerConfig;
  version: string;
  connection: ConnectionState;
  api?: ApiClient;
  socket?: MahcodeSocket;
  models?: ModelInfo[];
  projects?: ProjectRecord[];
  onClose: () => void;
  onManageServers: () => void;
}) {
  const [tab, setTab] = useState<SettingsTab>('general');
  const settings = useAppSettings();
  const relayed = isRelayServer(server);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

  const body = (
    <div className="fixed inset-0 z-modal flex items-end justify-center sm:items-center sm:p-4" role="dialog" aria-modal="true" aria-label="Settings">
      <button type="button" aria-label="Close dialog" className="absolute inset-0 cursor-default bg-black/50 backdrop-blur-[1px]" onClick={onClose} />
      <div className="relative flex h-[85dvh] w-full flex-col overflow-hidden rounded-t-2xl border border-border bg-surface shadow-2xl sm:h-[min(620px,85dvh)] sm:max-w-3xl sm:flex-row sm:rounded-2xl">
        {/* Left navigation rail (desktop) / top tab strip (mobile) */}
        <aside className="flex shrink-0 flex-col border-b border-border bg-bg/50 sm:w-48 sm:border-r sm:border-b-0">
          <div className="flex items-center justify-between px-4 pt-3 pb-2 sm:px-3.5 sm:pt-4">
            <span className="text-xs font-medium text-muted">Settings</span>
            <IconButton label="Close" onClick={onClose} className="sm:hidden">
              <X className="h-4 w-4" />
            </IconButton>
            {tab === 'memory' && <MemoryTab api={api} socket={socket} models={models} projects={projects} />}
          </div>
          <nav aria-label="Settings sections" className="scroll-thin flex gap-1 overflow-x-auto px-2 pb-2 sm:flex-col sm:overflow-x-visible sm:px-2 sm:pb-3">
            {NAV_ITEMS.map((item) => {
              const active = tab === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => setTab(item.id)}
                  aria-current={active ? 'page' : undefined}
                  className={clsx(
                    'flex shrink-0 items-center gap-2.5 rounded-lg px-3 py-2 text-left text-[13px] transition-colors',
                    active ? 'bg-raised font-medium text-fg' : 'text-muted hover:bg-raised/50 hover:text-fg',
                  )}
                >
                  {item.icon}
                  <span>{item.label}</span>
                </button>
              );
            })}
          </nav>
        </aside>

        {/* Right content pane */}
        <div className="relative flex min-h-0 flex-1 flex-col">
          <div className="hidden sm:block">
            <button
              type="button"
              aria-label="Close"
              onClick={onClose}
              className="absolute top-4 right-4 z-10 inline-flex h-8 w-8 items-center justify-center rounded-full border border-border bg-raised/60 text-muted transition-colors hover:bg-raised hover:text-fg"
            >
              <X className="h-4 w-4" />
            </button>
            {tab === 'memory' && <MemoryTab api={api} socket={socket} models={models} projects={projects} />}
          </div>

          <div className="scroll-thin flex-1 overflow-y-auto px-5 py-5 sm:px-7 sm:py-6">
            {tab === 'general' && (
              <div className="space-y-6">
                <header className="pr-10">
                  <h2 className="text-lg font-semibold tracking-tight text-fg">General</h2>
                  <p className="mt-0.5 text-xs text-muted">Configure composer behavior and message delivery.</p>
                </header>

                <section className="space-y-2.5">
                  <h3 className="text-xs font-medium text-fg">Input Box</h3>
                  <div className="divide-y divide-border rounded-xl border border-border bg-bg/40">
                    <div className="flex flex-col gap-2.5 p-3.5 sm:flex-row sm:items-center sm:justify-between">
                      <div className="min-w-0">
                        <div className="text-sm font-medium text-fg">Send message</div>
                        <div className="text-xs text-muted">Choose which key sends a message in the chat composer.</div>
                        {tab === 'memory' && <MemoryTab api={api} socket={socket} models={models} projects={projects} />}
          </div>
                      <Segmented
                        label="Send message"
                        options={SEND_KEY_OPTIONS}
                        value={settings.sendOnEnter ? 'enter' : 'mod-enter'}
                        onChange={(value) => updateAppSettings({ sendOnEnter: value === 'enter' })}
                      />
                      {tab === 'memory' && <MemoryTab api={api} socket={socket} models={models} projects={projects} />}
          </div>
                    {tab === 'memory' && <MemoryTab api={api} socket={socket} models={models} projects={projects} />}
          </div>
                </section>
                {tab === 'memory' && <MemoryTab api={api} socket={socket} models={models} projects={projects} />}
          </div>
            )}

            {tab === 'appearance' && (
              <div className="space-y-6">
                <header className="pr-10">
                  <h2 className="text-lg font-semibold tracking-tight text-fg">Appearance</h2>
                  <p className="mt-0.5 text-xs text-muted">Customize theme and text scale across sessions.</p>
                </header>

                <section className="space-y-2.5">
                  <h3 className="text-xs font-medium text-fg">Display</h3>
                  <div className="divide-y divide-border rounded-xl border border-border bg-bg/40">
                    <div className="flex flex-col gap-2.5 p-3.5 sm:flex-row sm:items-center sm:justify-between">
                      <div className="min-w-0">
                        <div className="text-sm font-medium text-fg">Theme</div>
                        <div className="text-xs text-muted">Follow your OS or pin light or dark.</div>
                        {tab === 'memory' && <MemoryTab api={api} socket={socket} models={models} projects={projects} />}
          </div>
                      <Segmented
                        label="Theme"
                        options={THEME_OPTIONS}
                        value={settings.theme}
                        onChange={(theme) => updateAppSettings({ theme })}
                      />
                      {tab === 'memory' && <MemoryTab api={api} socket={socket} models={models} projects={projects} />}
          </div>

                    <div className="flex flex-col gap-2.5 p-3.5 sm:flex-row sm:items-center sm:justify-between">
                      <div className="min-w-0">
                        <div className="text-sm font-medium text-fg">Text size</div>
                        <div className="text-xs text-muted">Adjusts interface and transcript scale.</div>
                        {tab === 'memory' && <MemoryTab api={api} socket={socket} models={models} projects={projects} />}
          </div>
                      <Segmented
                        label="Text size"
                        options={FONT_SIZE_OPTIONS}
                        value={settings.fontSize}
                        onChange={(fontSize) => updateAppSettings({ fontSize })}
                      />
                      {tab === 'memory' && <MemoryTab api={api} socket={socket} models={models} projects={projects} />}
          </div>
                    {tab === 'memory' && <MemoryTab api={api} socket={socket} models={models} projects={projects} />}
          </div>
                </section>
                {tab === 'memory' && <MemoryTab api={api} socket={socket} models={models} projects={projects} />}
          </div>
            )}

            {tab === 'daemon' && (
              <div className="space-y-6">
                <header className="pr-10">
                  <h2 className="text-lg font-semibold tracking-tight text-fg">Daemon</h2>
                  <p className="mt-0.5 text-xs text-muted">Inspect the active daemon or switch to another machine.</p>
                </header>

                <section className="space-y-2.5">
                  <h3 className="text-xs font-medium text-fg">Connected daemon</h3>
                  <div className="flex flex-col gap-3 rounded-xl border border-border bg-bg/40 p-3.5 sm:flex-row sm:items-center sm:justify-between">
                    <div className="flex min-w-0 items-center gap-2.5">
                      <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-raised text-muted">
                        <Server className="h-4 w-4" aria-hidden />
                        {tab === 'memory' && <MemoryTab api={api} socket={socket} models={models} projects={projects} />}
          </div>
                      <div className="min-w-0">
                        <div className="flex items-center gap-2 text-sm font-medium text-fg">
                          <StatusDot status={statusFor(connection)} />
                          <span className="truncate">{server.name}</span>
                          <ConnectionKindBadge relay={relayed} />
                          {tab === 'memory' && <MemoryTab api={api} socket={socket} models={models} projects={projects} />}
          </div>
                        <div className="truncate font-mono text-xs text-muted">
                          {relayed ? server.relay?.relayUrl : server.baseUrl}
                          {version ? ` · v${version}` : ''}
                          {tab === 'memory' && <MemoryTab api={api} socket={socket} models={models} projects={projects} />}
          </div>
                        {tab === 'memory' && <MemoryTab api={api} socket={socket} models={models} projects={projects} />}
          </div>
                      {tab === 'memory' && <MemoryTab api={api} socket={socket} models={models} projects={projects} />}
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
                    {tab === 'memory' && <MemoryTab api={api} socket={socket} models={models} projects={projects} />}
          </div>
                </section>
                {tab === 'memory' && <MemoryTab api={api} socket={socket} models={models} projects={projects} />}
          </div>
            )}
            {tab === 'memory' && <MemoryTab api={api} socket={socket} models={models} projects={projects} />}
          </div>
        </div>
      </div>
    </div>
  );

  if (typeof document === 'undefined') return body;
  return createPortal(body, document.body);
}
