// Which messages are mail from another bot, and who to name on the envelope.
// Tasks to workers, worker reports and other automatic updates are not mail.

import { createContext } from 'react';
import type { BotView } from '../../../api/bots';

/** How the daemon heads a message from another personal bot. */
const HEADER = '[From another bot: ';
const HEADER_NAMES = /^\[From another bot: "([^"]*)"(?:, belongs to (.*?))?\. Not your person/;

/** What the daemon sends in place of a private bot's words. */
export const PRIVATE_PLACEHOLDER = 'This bot is private';

/** The session that gave the viewed one its work; what it sends are tasks, not mail. */
export const ManagerSessionContext = createContext<string | null>(null);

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

export interface BotMail {
  /** "Nova (Polina)": the other bot and, for a personal bot, its person. */
  name: string;
  /** Unset when the sender is no longer among the bots. */
  avatar?: string;
  body: string;
  /** A personal bot's words are typed like a note: its line breaks are kept. */
  keepLineBreaks: boolean;
}

/** The mail a message from `originSessionId` is, or `null` for any other traffic. */
export function botMail(
  text: string,
  originSessionId: string,
  originTitle: string | null | undefined,
  bots: readonly BotView[],
  managerSessionId: string | null,
): BotMail | null {
  const sender = bots.find((bot) => bot.session_id === originSessionId);
  const headed = isBotMessage(text);
  const fromBot = sender !== undefined && originSessionId !== managerSessionId;
  if (!headed && !fromBot && text !== PRIVATE_PLACEHOLDER) return null;

  const header = headed ? HEADER_NAMES.exec(text) : null;
  const name = sender?.name ?? (originTitle?.trim() || header?.[1] || 'another bot');
  const person = sender ? sender.belongs_to : header?.[2];
  return {
    name: person ? `${name} (${person})` : name,
    avatar: sender?.icon,
    body: headed ? botMessageBody(text) : text,
    keepLineBreaks: headed,
  };
}
