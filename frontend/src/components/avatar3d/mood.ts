/** The bot's real state, as a mood of the character. */
import { botAvatarMood, type BotAvatarMood } from '../bots/botAnimatedAvatars';

export interface CharacterSignals {
  running: boolean;
  compacting: boolean;
  /** A question or permission prompt is waiting. */
  asking: boolean;
  /** A reply finished a moment ago, or an unread one is waiting. */
  newReply: boolean;
  /** Sessions the bot started that are still working. */
  waitingOn: number;
}

export function characterMood(signals: CharacterSignals): BotAvatarMood {
  return botAvatarMood(
    {
      status: signals.running ? 'running' : 'idle',
      attention: signals.asking ? 'question' : null,
      unread: signals.newReply,
      compacting: signals.compacting,
    },
    signals.waitingOn,
  );
}
