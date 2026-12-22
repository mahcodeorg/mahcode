import type { BotView } from '../../api/bots';
import { BOT_DRAG_TYPE, SESSION_DRAG_TYPE } from '../../tabs/pinnedTabs';

/** Populate `dataTransfer` when dragging a project bot into the tab bar. */
export function writeBotDragData(
  dataTransfer: Pick<DataTransfer, 'setData' | 'effectAllowed'>,
  bot: Pick<BotView, 'id' | 'session_id'>,
): void {
  dataTransfer.setData(SESSION_DRAG_TYPE, bot.session_id);
  dataTransfer.setData(BOT_DRAG_TYPE, bot.id);
  dataTransfer.effectAllowed = 'move';
}
