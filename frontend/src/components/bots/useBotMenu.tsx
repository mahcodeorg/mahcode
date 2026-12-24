import { Settings } from 'lucide-react';
import { useContext, useState } from 'react';
import type { BotView } from '../../api/bots';
import { PointMenu } from '../sidebar/PointMenu';
import { ReorderItems } from '../sidebar/ReorderMenu';
import type { MenuPoint } from '../sidebar/sidebarActions';
import { MenuItem, MenuSeparator } from '../ui/Menu';
import { BotPreferencesContext } from './BotPreferences';

export interface BotMoves {
  onUp?: () => void;
  onDown?: () => void;
}

/**
 * The action menu of a sidebar bot: Preferences, then Move up / Move down where
 * the list can be reordered (`movesFor`).
 */
export function useBotMenu(movesFor?: (botId: string) => BotMoves) {
  const openPreferences = useContext(BotPreferencesContext);
  const [open, setOpen] = useState<{
    id: string;
    name: string;
    at: MenuPoint;
    opener: HTMLElement | null;
  } | null>(null);
  const close = () => setOpen(null);

  const onMenu = (bot: BotView) =>
    openPreferences || movesFor
      ? (at: MenuPoint) =>
          setOpen({ id: bot.id, name: bot.name, at, opener: document.activeElement as HTMLElement | null })
      : undefined;

  let menu = null;
  if (open) {
    const moves = movesFor?.(open.id);
    const closing = (move?: () => void) =>
      move &&
      (() => {
        close();
        move();
      });
    menu = (
      <PointMenu at={open.at} label={`Actions for ${open.name}`} onClose={close}>
        {openPreferences ? (
          <MenuItem
            icon={<Settings className="h-4 w-4" />}
            onSelect={() => {
              close();
              openPreferences(open.id, open.opener);
            }}
          >
            Preferences
          </MenuItem>
        ) : null}
        {openPreferences && moves ? <MenuSeparator /> : null}
        {moves ? <ReorderItems onUp={closing(moves.onUp)} onDown={closing(moves.onDown)} /> : null}
      </PointMenu>
    );
  }
  return { onMenu, menu };
}
