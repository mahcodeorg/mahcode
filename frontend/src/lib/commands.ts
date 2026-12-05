// Slash-command catalog and parsing, mirroring the TUI exactly:
// crates/mahcode-tui/src/widgets/commands.rs (COMMAND_CATALOG, filter_commands)
// crates/mahcode-tui/src/app_modal.rs        (refresh_suggestions, handle_slash_command)

export type CommandName =
  | 'model'
  | 'sessions'
  | 'new'
  | 'rename'
  | 'delete'
  | 'compact'
  | 'handoff'
  | 'watchdog'
  | 'clear'
  | 'refresh-models'
  | 'help'
  | 'exit';

export interface CommandSuggestion {
  /** Primary trigger, with the leading `/`. */
  command: `/${CommandName}`;
  /** Alternative triggers resolving to the same command. */
  aliases: readonly string[];
  description: string;
  /** Enter fills `"/cmd "` into the composer instead of executing. */
  prefillOnEnter: boolean;
}

/** Display order matches the TUI; the first entry is the top match for a bare `/`. */
export const COMMAND_CATALOG: readonly CommandSuggestion[] = [
  { command: '/model', aliases: ['/models'], description: 'Select active LLM model', prefillOnEnter: false },
  { command: '/sessions', aliases: [], description: 'Search and switch sessions', prefillOnEnter: false },
  { command: '/new', aliases: [], description: 'Start a new session', prefillOnEnter: false },
  { command: '/rename', aliases: [], description: 'Rename current session', prefillOnEnter: false },
  { command: '/delete', aliases: ['/delete-session'], description: 'Delete current session', prefillOnEnter: false },
  { command: '/compact', aliases: [], description: 'Trigger context compaction', prefillOnEnter: false },
  { command: '/handoff', aliases: [], description: 'Summarize session and hand off to a new session', prefillOnEnter: false },
  { command: '/watchdog', aliases: [], description: 'Enable or disable the watchdog for this session', prefillOnEnter: true },
  { command: '/clear', aliases: [], description: 'Clear terminal transcript', prefillOnEnter: false },
  {
    command: '/refresh-models',
    aliases: ['/refresh-providers'],
    description: 'Force refresh remote model providers and model cache',
    prefillOnEnter: false,
  },
  { command: '/help', aliases: [], description: 'View keybindings cheatsheet', prefillOnEnter: false },
  { command: '/exit', aliases: ['/quit'], description: 'Exit the harness', prefillOnEnter: false },
];

const bare = (trigger: string) => (trigger.startsWith('/') ? trigger.slice(1) : trigger).toLowerCase();

function triggers(s: CommandSuggestion): string[] {
  return [s.command, ...s.aliases].map(bare);
}

/**
 * Commands matching `query` (text after `/`): prefix match on the command or
 * any alias, falling back to substring match when nothing has the prefix.
 */
export function filterCommands(query: string, catalog: readonly CommandSuggestion[] = COMMAND_CATALOG): CommandSuggestion[] {
  if (!query) return [...catalog];
  const needle = query.toLowerCase();
  const prefix = catalog.filter((s) => triggers(s).some((t) => t.startsWith(needle)));
  if (prefix.length > 0) return prefix;
  return catalog.filter((s) => triggers(s).some((t) => t.includes(needle)));
}

/** The popup is shown while the buffer is `/` followed by a single word (no whitespace yet). */
export function suggestionQuery(buffer: string): string | null {
  if (!buffer.startsWith('/')) return null;
  const rest = buffer.slice(1);
  return /\s/.test(rest) ? null : rest;
}

export type ParsedCommand =
  | { kind: 'command'; name: CommandName; arg: string; raw: string }
  | { kind: 'unknown'; raw: string };

const ALIASES: Record<string, CommandName> = Object.fromEntries(
  COMMAND_CATALOG.flatMap((s) => triggers(s).map((t) => [t, bare(s.command) as CommandName])),
);

/**
 * Parses submitted composer text. Returns `null` when it is not a slash
 * command and must be sent as a normal message (e.g. `/Users/me/file.rs`,
 * or a first token with characters outside `[A-Za-z0-9_-]`).
 */
export function parseSlashCommand(content: string): ParsedCommand | null {
  const trimmed = content.trimStart();
  const first = trimmed.split(/\s+/, 1)[0] ?? '';
  if (!first.startsWith('/')) return null;
  const cmd = first.slice(1);
  if (!cmd || !/^[A-Za-z0-9_-]+$/.test(cmd)) return null;
  const name = ALIASES[cmd];
  if (!name) return { kind: 'unknown', raw: content.trim() };
  return { kind: 'command', name, arg: trimmed.slice(first.length).trim(), raw: content.trim() };
}

/** Watchdog option: `on` / `off`; anything else (including empty) is a usage error. */
export function parseWatchdogArg(arg: string): boolean | null {
  if (arg === 'on') return true;
  if (arg === 'off') return false;
  return null;
}

/** What Enter does with the highlighted suggestion. */
export function acceptOnEnter(suggestion: CommandSuggestion): { prefill: string } | { execute: string } {
  return suggestion.prefillOnEnter ? { prefill: `${suggestion.command} ` } : { execute: suggestion.command };
}

/** Highlighted row, remembered together with the query it was chosen for. */
export interface SlashSelection {
  query: string | null;
  index: number;
}

/** Index Enter/Tab act on: top match for a new query, clamped to the list otherwise. */
export function resolveSelection(selection: SlashSelection, query: string | null, count: number): number {
  if (count <= 0 || selection.query !== query) return 0;
  return Math.min(Math.max(0, selection.index), count - 1);
}
