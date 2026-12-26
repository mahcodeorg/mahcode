// Mail this chat's bot sent: a `send_message` or `message_bot` call whose
// recipient is another bot. Everything else stays an ordinary tool row.

import { isPersonalBot, type BotView } from '../../../api/bots';
import type { ToolCard } from '../../../session/state';
import { parseArgs } from '../tools/fileChanges';

export type SentState = 'sending' | 'sent' | 'failed' | 'unconfirmed';

export interface SentMail {
  name: string;
  avatar?: string;
  body: string;
  /** Unset when the recipient could not be told. */
  sessionId?: string;
  state: SentState;
  error?: string;
  /** A personal bot's words are typed like a note: its line breaks are kept. */
  keepLineBreaks: boolean;
}

type Tool = 'send_message' | 'message_bot';

/**
 * mahcode's own tool under any engine's name for it: bare, `mcp__<server>__x`,
 * `<server>.x`, `<server>/x`, or wrapped in `call_mcp_tool`.
 */
function mailCall(card: ToolCard): { tool: Tool; args: Record<string, unknown> } | null {
  let name = card.name.trim();
  let args = parseArgs(card.args);
  if (name === 'call_mcp_tool' && args) {
    const server = String(args.ServerName ?? args.server_name ?? '');
    name = `${server}/${String(args.ToolName ?? args.tool_name ?? '')}`;
    args = parseArgs(args.Arguments ?? args.arguments);
  }
  const match = /^(?:mcp__[\w-]*mahcode[\w-]*__|[\w-]*mahcode[\w-]*[./])?(send_message|message_bot)$/.exec(name);
  return match && args ? { tool: match[1] as Tool, args } : null;
}

function str(value: unknown): string {
  return typeof value === 'string' ? value.trim() : '';
}

/** The words of a failed call, without the MCP envelope around them. */
function errorText(output: string | null): string {
  let text = output?.trim() ?? '';
  try {
    const parsed = JSON.parse(text) as { content?: { text?: unknown }[]; error?: unknown; message?: unknown };
    text = str(parsed.content?.[0]?.text) || str(parsed.error) || str(parsed.message) || text;
  } catch {
    // Plain text already.
  }
  return text.replace(/^(MCP error -?\d+|Error):\s*/i, '').slice(0, 300) || 'The message was not delivered';
}

function stateOf(card: ToolCard): { state: SentState; error?: string } {
  if (card.isError) return { state: 'failed', error: errorText(card.output) };
  if (card.steered === 'skipped') return { state: 'failed', error: 'Skipped before it was sent' };
  if (card.interrupted) return { state: 'unconfirmed' };
  return { state: card.completed ? 'sent' : 'sending' };
}

/** The bot `message_bot` means by `to`, matched the way the daemon matches it. */
function personalBot(bots: readonly BotView[], own: BotView, to: string): BotView | undefined {
  const others = bots.filter((bot) => isPersonalBot(bot) && bot.id !== own.id);
  const short = to.split(/[,(]/)[0]!.trim();
  const same = (value: string | undefined) => [to, short].some((t) => t.toLowerCase() === value?.toLowerCase());
  let found = others.filter((bot) => same(bot.name));
  if (found.length === 0) found = others.filter((bot) => same(bot.belongs_to));
  return found.length === 1 ? found[0] : undefined;
}

export function sentMail(card: ToolCard, bots: readonly BotView[], sessionId: string | null): SentMail | null {
  const own = bots.find((bot) => bot.session_id === sessionId);
  const call = own && mailCall(card);
  if (!own || !call) return null;
  const { tool, args } = call;
  const body = str(tool === 'message_bot' ? args.text : args.content);
  const to = str(tool === 'message_bot' ? args.to : args.session_id);
  if (!body || !to) return null;

  const status = stateOf(card);
  const other = tool === 'message_bot' ? personalBot(bots, own, to) : bots.find((bot) => bot.session_id === to);
  if (other?.id === own.id) return null;
  if (!other && tool === 'send_message') {
    // A session that does not exist cannot be told apart from a bot's.
    if (status.state !== 'failed' || !/session not found|invalid session_id/i.test(status.error ?? '')) return null;
  }
  const name = other?.name ?? (tool === 'message_bot' ? to : 'unknown recipient');
  return {
    name: other?.belongs_to ? `${name} (${other.belongs_to})` : name,
    avatar: other?.icon,
    body,
    sessionId: other?.session_id,
    keepLineBreaks: tool === 'message_bot',
    ...status,
  };
}
