// Live activity line: what the agent is doing right now while a turn runs.
// `nextPhase` tracks stream phases in the reducer; `deriveActivity` turns the
// session view state into one quiet status line (the web counterpart of the
// TUI's `▪▪▪ thinking…` running indicator).

import type { BackgroundProcess, SystemEvent } from '../api/types';
import { summarizeToolArgs } from '../lib/format';
import { canonicalTool } from '../components/session/tools/canonical';
import { parseArgs } from '../components/session/tools/fileChanges';
import { quietLabel } from '../components/session/tools/labels';
import { commandLabel, runningProcesses } from './processModel';
import { SUBAGENT_TOOLS, type SessionViewState, type StreamPhase, type ToolCard } from './state';

/** No event for this long (and nothing long-running in flight) reads as "quiet". */
export const QUIET_AFTER_MS = 20_000;

export type ActivityKind =
  | 'approval'
  | 'question'
  | 'compacting'
  | 'retry'
  | 'tool'
  | 'subagent'
  | 'preparing'
  | 'thinking'
  | 'writing'
  | 'quiet'
  | 'working'
  | 'background';

export interface Activity {
  kind: ActivityKind;
  /** Short phase label without trailing ellipsis, e.g. `Running Bash`. */
  label: string;
  /** Optional subject shown after a separator, e.g. the command or path. */
  detail?: string;
  /** Start of the current phase (ms), for the elapsed timer. */
  since: number | null;
  /** Approximate tokens streamed in the current step (thinking / writing). */
  tokens?: number;
  /** The running calls a `tool` line stands for. */
  cards?: ToolCard[];
  /** The running processes a `background` line stands for. */
  processes?: BackgroundProcess[];
}

export type ActivitySource = Pick<
  SessionViewState,
  'items' | 'phase' | 'lastEventAt' | 'turnStartedAt' | 'retry' | 'permissions' | 'question' | 'compacting' | 'subagents'
> & {
  /** A model switch is being summarized; its own line says so. */
  migration?: unknown;
  /** Background processes of the session; reported while no turn runs. */
  processes?: BackgroundProcess[];
};

/** Phase after `event`; `null` once the turn is no longer running. */
export function nextPhase(phase: StreamPhase | null, event: SystemEvent, running: boolean, now: number): StreamPhase | null {
  if (!running) return null;
  switch (event.type) {
    case 'thinking_delta':
      return phase?.kind === 'thinking' ? phase : { kind: 'thinking', since: now };
    case 'token_delta':
      if (!event.delta) return phase;
      return phase?.kind === 'writing' ? phase : { kind: 'writing', since: now };
    case 'tool_call_pending':
      return { kind: 'preparing', since: now, callId: event.call_id, tool: event.tool_name };
    case 'tool_started':
      return null;
    case 'compaction_started':
      return { kind: 'compacting', since: now };
    case 'tool_completed':
    case 'provider_retry':
    case 'compaction_completed':
    case 'turn_completed':
      return { kind: 'model', since: now };
    case 'session_status_changed':
      return phase ?? { kind: 'model', since: now };
    default:
      return phase;
  }
}

/** Canonical names of tools that run a shell command, on any engine. */
const COMMAND_TOOLS = new Set(['shell', 'bash', 'exec_command', 'shell_command', 'local_shell', 'execute_command']);

const isCommandTool = (name: string, args?: unknown): boolean => COMMAND_TOOLS.has(canonicalTool(name, args ?? {}).name);

/** The full command of a shell call; null for other tools. */
export function commandOf(card: Pick<ToolCard, 'name' | 'args'>): string | null {
  const { name, args } = canonicalTool(card.name, card.args);
  if (!COMMAND_TOOLS.has(name)) return null;
  const record = parseArgs(args);
  const command = record?.command ?? record?.cmd;
  return typeof command === 'string' && command.trim() ? command : null;
}

/** Tool name as shown to the user: any shell is a `command`, `read` → `Read`. */
function displayName(name: string, args?: unknown): string {
  if (isCommandTool(name, args)) return 'command';
  return name ? name[0]!.toUpperCase() + name.slice(1) : 'tool';
}

/** One line; the view cuts it to the width it has. */
function toolSubject(card: ToolCard): string {
  // quietLabel canonicalizes engine names (Bash, edit_file, …) itself.
  return commandOf(card)?.replace(/\s+/g, ' ').trim() || quietLabel(card.name, card.args, true).subject || summarizeToolArgs(card.args, 300);
}

function str(value: unknown): string {
  return typeof value === 'string' ? value.trim() : '';
}

function subagentName(card: ToolCard): string {
  if (card.child?.agent) return card.child.agent;
  const args = card.args && typeof card.args === 'object' ? (card.args as Record<string, unknown>) : {};
  return str(args.agent) || str(args.subagent_type) || str(args.name) || str(args.description);
}

/**
 * Tool cards still executing: all of the current turn (since the last accepted
 * user message), and earlier calls without a result, which a steered message
 * left running.
 */
function runningCards(items: ActivitySource['items']): ToolCard[] {
  const cards: ToolCard[] = [];
  let earlier = false;
  for (let i = items.length - 1; i >= 0; i -= 1) {
    const item = items[i]!;
    if (item.kind === 'user' && !item.delivery) earlier = true;
    if (item.kind !== 'assistant') continue;
    // A finished spawn call with a still-running child is a background
    // subagent: reported after the parent's own stream phase, not here.
    cards.push(...item.tools.filter((card) => !card.completed && !(earlier && card.output !== null)));
  }
  return cards;
}

function isSubagentCard(card: ToolCard): boolean {
  return SUBAGENT_TOOLS.has(card.name) || card.child !== undefined;
}

function earliest(cards: ToolCard[]): number | null {
  const times = cards.map((c) => c.startedAt ?? c.child?.startedAt).filter((t): t is number => typeof t === 'number');
  return times.length ? Math.min(...times) : null;
}

function retryReason(error: string): string {
  if (/rate.?limit|429|too many requests/i.test(error)) return 'rate limit';
  if (/overload|529|capacity/i.test(error)) return 'overloaded';
  if (/timeout|timed out|no event for/i.test(error)) return 'timeout';
  return 'provider error';
}

/** Text streamed by the step that is currently open, as a rough token estimate. */
function streamedTokens(items: ActivitySource['items'], field: 'thinking' | 'content'): number | undefined {
  const last = items[items.length - 1];
  if (last?.kind !== 'assistant' || !last.streaming) return undefined;
  const text = field === 'thinking' ? (last.thinking ?? '') : last.content;
  return text.length >= 400 ? Math.round(text.length / 4) : undefined;
}

function toolActivity(cards: ToolCard[]): Activity | null {
  if (cards.length === 0) return null;
  const since = earliest(cards);
  const subagents = cards.filter(isSubagentCard);
  if (subagents.length === cards.length) {
    if (subagents.length === 1) {
      const name = subagentName(subagents[0]!);
      return { kind: 'subagent', label: name ? `Waiting for subagent ${name}` : 'Waiting for subagent', since };
    }
    return { kind: 'subagent', label: `Waiting for ${subagents.length} subagents`, since };
  }
  if (cards.length === 1) {
    const card = cards[0]!;
    const detail = toolSubject(card);
    return { kind: 'tool', label: `Running ${displayName(card.name, card.args)}`, detail: detail || undefined, since, cards };
  }
  const names = [...new Set(cards.map((c) => displayName(c.name, c.args)))];
  if (names.length === 1 && names[0] === 'command') return { kind: 'tool', label: `Running ${cards.length} commands`, since, cards };
  return { kind: 'tool', label: `Running ${cards.length} tools`, detail: names.join(', '), since, cards };
}

function backgroundSubagents(source: ActivitySource): Activity | null {
  const running = Object.values(source.subagents).filter((link) => link.status === 'running');
  if (running.length === 0) return null;
  const since = Math.min(...running.map((link) => link.startedAt ?? Number.POSITIVE_INFINITY));
  const label = running.length === 1 ? `Waiting for subagent ${running[0]!.agent ?? ''}`.trim() : `Waiting for ${running.length} subagents`;
  return { kind: 'subagent', label, since: Number.isFinite(since) ? since : null };
}

/** `N background processes running · <newest command>` for an idle session. */
export function backgroundProcessActivity(processes: BackgroundProcess[] | undefined): Activity | null {
  const running = runningProcesses(processes ?? []);
  const newest = running[0];
  if (!newest) return null;
  const label = running.length === 1 ? '1 background process running' : `${running.length} background processes running`;
  const command = commandLabel(newest.command);
  const started = Date.parse(newest.started_at);
  return {
    kind: 'background',
    label,
    detail: command,
    since: Number.isNaN(started) ? null : started,
    processes: running,
  };
}

/**
 * The single activity line for a running turn (or, when idle, for running
 * background processes), otherwise `null`. Priority:
 * blocked on the user, compaction, retry, running tools/subagents, a tool call
 * being generated, then the stream phase, with a "quiet" fallback when the
 * model has sent nothing for `QUIET_AFTER_MS`.
 */
export function deriveActivity(source: ActivitySource, running: boolean, now: number): Activity | null {
  if (source.migration) return null;
  if (!running) return backgroundProcessActivity(source.processes);
  const { phase } = source;
  const lastAt = source.lastEventAt ?? source.turnStartedAt;

  const permission = source.permissions[0];
  if (permission) {
    return { kind: 'approval', label: 'Waiting for approval', detail: isCommandTool(permission.tool_name) ? 'Command' : displayName(permission.tool_name), since: null };
  }
  if (source.question) return { kind: 'question', label: 'Waiting for your answer', since: null };
  if (source.compacting || phase?.kind === 'compacting') {
    return { kind: 'compacting', label: 'Compacting context', since: phase?.kind === 'compacting' ? phase.since : null };
  }
  if (source.retry) {
    const { retry } = source;
    const remaining = Math.max(0, retry.retryInSeconds - Math.floor((now - retry.at) / 1000));
    const detail = `attempt ${retry.attempt}/${retry.maxRetries}${remaining > 0 ? ` in ${remaining}s` : ''}`;
    return { kind: 'retry', label: `Retrying (${retryReason(retry.error)})`, detail, since: null };
  }

  const tools = toolActivity(runningCards(source.items));
  if (tools) return tools;
  if (phase?.kind === 'preparing') {
    return { kind: 'preparing', label: `Preparing ${displayName(phase.tool)}`, since: phase.since };
  }

  const quietFor = lastAt !== null ? now - lastAt : 0;
  if (quietFor < QUIET_AFTER_MS) {
    if (phase?.kind === 'thinking') {
      return { kind: 'thinking', label: 'Thinking', since: phase.since, tokens: streamedTokens(source.items, 'thinking') };
    }
    if (phase?.kind === 'writing') {
      return { kind: 'writing', label: 'Writing response', since: phase.since, tokens: streamedTokens(source.items, 'content') };
    }
  }
  const background = backgroundSubagents(source);
  if (background) return background;
  if (quietFor >= QUIET_AFTER_MS) return { kind: 'quiet', label: 'Working', detail: `no output for ${Math.floor(quietFor / 1000)}s`, since: null };
  return { kind: 'working', label: 'Working', since: phase?.since ?? lastAt };
}
