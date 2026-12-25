import { useContext } from 'react';
import { isPersonalBot } from '../../../api/bots';
import { BotAvatar } from '../../bots/BotAvatar';
import { BotDirectoryContext } from '../../bots/botDirectory';
import { OriginMessageRow } from './TimelineRow';

/** How the daemon heads a message from another personal bot. */
const HEADER = '[From another bot: ';

/** What the daemon sends in place of a private bot's words. */
export const PRIVATE_PLACEHOLDER = 'This bot is private';

export function isBotMessage(text: string): boolean {
  return text.startsWith(HEADER);
}

/** The words without the daemon's header and quoting, which are for the model. */
export function botMessageBody(text: string): string {
  return text
    .split('\n')
    .slice(1)
    .map((line) => line.replace(/^> ?/, ''))
    .join('\n');
}

export interface BotMessageRowProps {
  originSessionId: string;
  originTitle?: string | null;
  text: string;
  time?: string;
  onOpen?: () => void;
}

/** A message another personal bot sent, with its avatar, name and person. */
export function BotMessageRow({ originSessionId, originTitle, text, time, onOpen }: BotMessageRowProps) {
  const sender = useContext(BotDirectoryContext).find((bot) => isPersonalBot(bot) && bot.session_id === originSessionId);
  const name = sender?.name ?? originTitle?.trim();
  return (
    <OriginMessageRow
      kind="message"
      originTitle={sender?.belongs_to ? `${name} (${sender.belongs_to})` : name}
      originSessionId={originSessionId}
      body={isBotMessage(text) ? botMessageBody(text) : text}
      time={time}
      onOpen={onOpen}
      icon={sender ? <BotAvatar icon={sender.icon} sizeClass="h-4 w-4" roundedClass="rounded" animate={false} /> : undefined}
    />
  );
}
