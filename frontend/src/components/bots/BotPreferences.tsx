import { createContext, useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { automationEventOf } from '../../lib/automations/listState';
import type { BotView } from '../../api/bots';
import type { ApiClient } from '../../api/http';
import type { ModelInfo } from '../../api/types';
import type { MahcodeSocket } from '../../api/ws';
import type { BotOverviewActions } from '../session/overview/BotOverview';
import { BotSettingsModal } from '../session/overview/BotSettingsModal';
import { BotDirectoryContext } from './botDirectory';

/** Opens a bot's settings window; `returnFocus` gets the keyboard back on close. */
export type OpenBotPreferences = (botId: string, returnFocus?: HTMLElement | null) => void;

/** Opens the Fork bot dialog for `bot`. */
export type OpenBotFork = (bot: BotView) => void;

/** Absent where no settings window can be hosted; bot menus then omit Preferences. */
export const BotPreferencesContext = createContext<OpenBotPreferences | null>(null);

/** Absent where no fork dialog can be hosted; bot menus then omit Fork bot. */
export const BotForkContext = createContext<OpenBotFork | null>(null);

export interface BotPreferencesProviderProps {
  /** The active host's bots: the only ones the sidebar lists. */
  bots: readonly BotView[];
  api: ApiClient;
  socket: MahcodeSocket;
  models: readonly ModelInfo[];
  actions: Pick<BotOverviewActions, 'onUpdateBot' | 'onDeleteBot'>;
  onForkBot?: OpenBotFork;
  children: ReactNode;
}

/**
 * Hosts the settings window for any bot, whether or not its chat is open. It
 * sits above the sidebar, which unmounts with the phone drawer.
 */
export function BotPreferencesProvider({
  children,
  bots,
  onForkBot,
  ...props
}: BotPreferencesProviderProps) {
  const [openId, setOpenId] = useState<string | null>(null);
  const returnFocusRef = useRef<HTMLElement | null>(null);
  const open = useCallback<OpenBotPreferences>((botId, returnFocus = null) => {
    returnFocusRef.current = returnFocus;
    setOpenId(botId);
  }, []);
  const close = useCallback(() => {
    setOpenId(null);
    const target = returnFocusRef.current;
    if (target?.isConnected) target.focus();
  }, []);
  const bot = bots.find((b) => b.id === openId);

  return (
    <BotDirectoryContext.Provider value={bots}>
      <BotForkContext.Provider value={onForkBot ?? null}>
        <BotPreferencesContext.Provider value={open}>
          {children}
          {bot ? <BotPreferencesDialog key={bot.id} bot={bot} onClose={close} {...props} /> : null}
        </BotPreferencesContext.Provider>
      </BotForkContext.Provider>
    </BotDirectoryContext.Provider>
  );
}

function BotPreferencesDialog({
  bot,
  api,
  socket,
  models,
  actions,
  onClose,
}: Omit<BotPreferencesProviderProps, 'bots' | 'children'> & { bot: BotView; onClose: () => void }) {
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [schedulesRefreshKey, setSchedulesRefreshKey] = useState(0);
  const refreshSchedules = useCallback(() => setSchedulesRefreshKey((k) => k + 1), []);
  // Schedules also change on the daemon: a one-time one is removed after it runs.
  useEffect(
    () =>
      socket.onMessage((message) => {
        if (automationEventOf(message)) refreshSchedules();
      }),
    [socket, refreshSchedules],
  );

  return (
    <BotSettingsModal
      open
      bot={bot}
      models={models}
      api={api}
      socket={socket}
      botId={bot.id}
      projectId={bot.project_id}
      initialTab="general"
      onSchedulesChanged={refreshSchedules}
      schedulesRefreshKey={schedulesRefreshKey}
      saving={saving}
      error={error}
      onClose={() => {
        if (!saving) onClose();
      }}
      onSave={async (patch) => {
        setSaving(true);
        setError(null);
        try {
          await actions.onUpdateBot(bot.id, patch);
          onClose();
        } catch (err) {
          setError(err instanceof Error ? err.message : 'Failed to save bot settings');
        } finally {
          setSaving(false);
        }
      }}
      onDelete={(deleteFolder) => actions.onDeleteBot(bot.id, deleteFolder)}
    />
  );
}
