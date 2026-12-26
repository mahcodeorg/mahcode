import { Copy, GitFork, Settings } from 'lucide-react';
import { useContext, useState } from 'react';
import type { BotView } from '../../api/bots';
import { copyText } from '../../lib/clipboard';
import { PointMenu } from '../sidebar/PointMenu';
import { ReorderItems } from '../sidebar/ReorderMenu';
import type { MenuPoint } from '../sidebar/sidebarActions';
import { MenuItem, MenuSeparator } from '../ui/Menu';
import { toast } from '../ui/Toast';
import { BotForkContext, BotPreferencesContext } from './BotPreferences';

export interface BotMoves {
  onUp?: () => void;
  onDown?: () => void;
}

/**
 * The action menu of a sidebar bot: Preferences (when hosted), Copy bot name,
 * Fork bot (when hosted), then Move up / Move down where the list can be
 * reordered (`movesFor`).
 */
export function useBotMenu(movesFor?: (botId: string) => BotMoves) {
  const openPreferences = useContext(BotPreferencesContext);
  const openFork = useContext(BotForkContext);
  const [open, setOpen] = useState<{
    bot: BotView;
    at: MenuPoint;
    opener: HTMLElement | null;
  } | null>(null);
  const close = () => setOpen(null);

  const onMenu = (bot: BotView) => (at: MenuPoint) =>
    setOpen({ bot, at, opener: document.activeElement as HTMLElement | null });

  let menu = null;
  if (open) {
    const moves = movesFor?.(open.bot.id);
    const closing = (move?: () => void) =>
      move &&
      (() => {
        close();
        move();
      });
    menu = (
      <PointMenu at={open.at} label={`Actions for ${open.bot.name}`} onClose={close}>
        {openPreferences ? (
          <MenuItem
            icon={<Settings className="h-4 w-4" />}
            onSelect={() => {
              close();
              openPreferences(open.bot.id, open.opener);
            }}
          >
            Preferences
          </MenuItem>
        ) : null}
        <MenuItem
          icon={<Copy className="h-4 w-4" />}
          onSelect={() => {
            const name = open.bot.name;
            close();
            void copyText(name).then((ok) =>
              toast(ok ? 'Bot name copied' : 'Could not copy', ok ? 'info' : 'error'),
            );
          }}
        >
          Copy bot name
        </MenuItem>
        {openFork ? (
          <MenuItem
            icon={<GitFork className="h-4 w-4" />}
            onSelect={() => {
              const target = open.bot;
              close();
              openFork(target);
            }}
          >
            Fork bot
          </MenuItem>
        ) : null}
        {moves ? <MenuSeparator /> : null}
        {moves ? <ReorderItems onUp={closing(moves.onUp)} onDown={closing(moves.onDown)} /> : null}
      </PointMenu>
    );
  }
  return { onMenu, menu };
}
