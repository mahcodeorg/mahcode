// Pure presentation helpers for tool lines and grouped run sentences (§6.2).
// Maps native mahcode tools, external-engine aliases (Claude Code, Antigravity,
// Codex), and MCP tools onto phase-aware verbs, concise targets, and icon keys.

import { summarizeToolArgs } from '../../../lib/format';
import { SUBAGENT_TOOLS, type ToolCard } from '../../../session/state';
import { canonicalTool } from './canonical';
import { argPath, parseArgs, shortPath } from './fileChanges';

export type ToolPhase = 'running' | 'completed' | 'failed';

export type ToolLineIconKey =
  | 'read'
  | 'search'
  | 'list'
  | 'shell'
  | 'edit'
  | 'web'
  | 'mcp'
  | 'subagent'
  | 'todo'
  | 'other';

export interface ToolLineLabel {
  verb: string;
  target: string;
  icon: ToolLineIconKey;
  mono: boolean;
}

type PhaseVerbs = [running: string, completed: string, failed: string];

interface ToolSpec {
  verbs: PhaseVerbs;
  icon: ToolLineIconKey;
  mono: boolean;
}

const TOOL_SPECS: Record<string, ToolSpec> = {
  read: { verbs: ['Reading', 'Read', "Couldn't read"], icon: 'read', mono: true },
  edit: { verbs: ['Editing', 'Edited', "Couldn't edit"], icon: 'edit', mono: true },
  multiedit: { verbs: ['Editing', 'Edited', "Couldn't edit"], icon: 'edit', mono: true },
  str_replace: { verbs: ['Editing', 'Edited', "Couldn't edit"], icon: 'edit', mono: true },
  replace: { verbs: ['Editing', 'Edited', "Couldn't edit"], icon: 'edit', mono: true },
  write: { verbs: ['Writing', 'Wrote', "Couldn't write"], icon: 'edit', mono: true },
  create: { verbs: ['Writing', 'Wrote', "Couldn't write"], icon: 'edit', mono: true },
  create_file: { verbs: ['Writing', 'Wrote', "Couldn't write"], icon: 'edit', mono: true },
  patch: { verbs: ['Editing', 'Edited', "Couldn't edit"], icon: 'edit', mono: true },
  apply_patch: { verbs: ['Editing', 'Edited', "Couldn't edit"], icon: 'edit', mono: true },
  shell: { verbs: ['Running', 'Ran', "Couldn't run"], icon: 'shell', mono: true },
  bash: { verbs: ['Running', 'Ran', "Couldn't run"], icon: 'shell', mono: true },
  grep: { verbs: ['Searching', 'Searched', "Couldn't search"], icon: 'search', mono: true },
  glob: { verbs: ['Searching', 'Searched', "Couldn't search"], icon: 'search', mono: true },
  ls: { verbs: ['Listing', 'Listed', "Couldn't list"], icon: 'list', mono: true },
  list: { verbs: ['Listing', 'Listed', "Couldn't list"], icon: 'list', mono: true },
  web_fetch: { verbs: ['Fetching', 'Fetched', "Couldn't fetch"], icon: 'web', mono: true },
  webfetch: { verbs: ['Fetching', 'Fetched', "Couldn't fetch"], icon: 'web', mono: true },
  web_crawl: { verbs: ['Fetching', 'Fetched', "Couldn't fetch"], icon: 'web', mono: true },
  web_screenshot: { verbs: ['Fetching', 'Fetched', "Couldn't fetch"], icon: 'web', mono: true },
  web_search: { verbs: ['Searching', 'Searched', "Couldn't search"], icon: 'search', mono: false },
  websearch: { verbs: ['Searching', 'Searched', "Couldn't search"], icon: 'search', mono: false },
  todo: { verbs: ['Updating the plan', 'Updated the plan', "Couldn't update the plan"], icon: 'todo', mono: false },
  todowrite: { verbs: ['Updating the plan', 'Updated the plan', "Couldn't update the plan"], icon: 'todo', mono: false },
  todoread: { verbs: ['Reading', 'Read', "Couldn't read"], icon: 'todo', mono: false },
  question: { verbs: ['Asking', 'Asked', "Couldn't ask"], icon: 'other', mono: false },
  skill: { verbs: ['Loading skill', 'Loaded skill', "Couldn't load skill"], icon: 'other', mono: false },
  agents: { verbs: ['Listing', 'Listed', "Couldn't list"], icon: 'subagent', mono: false },
  child_sessions: { verbs: ['Checking subagents', 'Checked subagents', "Couldn't check subagents"], icon: 'subagent', mono: false },
  session_migration: { verbs: ['Switching', 'Switched', "Couldn't switch"], icon: 'other', mono: false },
};

export function toolPhase(card: Pick<ToolCard, 'completed' | 'isError'>): ToolPhase {
  if (!card.completed) return 'running';
  return card.isError ? 'failed' : 'completed';
}

function truncateText(text: string, max = 80): string {
  return text.length > max ? `${text.slice(0, max - 1)}…` : text;
}

function formatCommandTarget(command: string): string {
  const firstLine = command.split(/\r?\n/)[0]?.trim() ?? '';
  return truncateText(firstLine, 80);
}

function formatUrlTarget(rawUrl: string): string {
  const trimmed = rawUrl.trim();
  if (!trimmed) return '';
  try {
    const u = new URL(trimmed);
    const path = u.pathname === '/' ? '' : u.pathname;
    return truncateText(`${u.host}${path}`, 80);
  } catch {
    return truncateText(trimmed, 80);
  }
}

function patchTarget(record: Record<string, unknown> | null): string {
  if (!record) return '';
  const direct = argPath(record);
  if (direct) return shortPath(direct);
  if (Array.isArray(record.changes) && record.changes.length > 0) {
    if (record.changes.length === 1) {
      const first = parseArgs(record.changes[0]);
      const p = first ? argPath(first) : '';
      return p ? shortPath(p) : '1 file';
    }
    return `${record.changes.length} files`;
  }
  return '';
}

function str(record: Record<string, unknown> | null, ...keys: string[]): string {
  for (const key of keys) {
    const v = record?.[key];
    if (typeof v === 'string' && v.trim()) return v.replace(/\s+/g, ' ').trim();
  }
  return '';
}

function mcpParts(rawName: string, record: Record<string, unknown> | null): { server: string; tool: string } {
  if (rawName.startsWith('mcp__')) {
    const rest = rawName.slice('mcp__'.length);
    const sep = rest.indexOf('__');
    if (sep !== -1) {
      return { server: rest.slice(0, sep), tool: rest.slice(sep + 2) };
    }
    return { server: 'mcp', tool: rest };
  }
  const server = str(record, 'ServerName', 'server');
  const tool = str(record, 'ToolName', 'tool');
  return { server, tool };
}

function extractTarget(name: string, args: unknown): string {
  const record = parseArgs(args);
  switch (name) {
    case 'read':
    case 'edit':
    case 'multiedit':
    case 'str_replace':
    case 'replace':
    case 'write':
    case 'create':
    case 'create_file':
    case 'ls':
    case 'list': {
      const path = record ? argPath(record) : '';
      return path ? shortPath(path) : '';
    }
    case 'patch':
    case 'apply_patch':
      return patchTarget(record);
    case 'shell':
    case 'bash': {
      const cmd = record?.command;
      return typeof cmd === 'string' ? formatCommandTarget(cmd) : '';
    }
    case 'grep':
    case 'glob': {
      const pattern = str(record, 'pattern');
      const where = str(record, 'path');
      if (!pattern) return where ? shortPath(where) : '';
      return where ? `${truncateText(pattern, 48)} in ${shortPath(where)}` : truncateText(pattern, 64);
    }
    case 'web_search':
    case 'websearch':
      return truncateText(str(record, 'query', 'q'), 80);
    case 'web_fetch':
    case 'webfetch':
    case 'web_crawl':
    case 'web_screenshot':
      return formatUrlTarget(str(record, 'url', 'Url'));
    case 'todo':
    case 'todowrite': {
      const todos = record?.todos;
      return Array.isArray(todos) ? `${todos.length} item${todos.length === 1 ? '' : 's'}` : '';
    }
    case 'todoread':
      return 'plan';
    case 'skill':
      return str(record, 'name', 'skill');
    case 'agents':
      return str(record, 'pattern', 'query', 'name');
    case 'child_sessions':
      return str(record, 'action', 'child_session_id');
    case 'session_migration': {
      const from = str(record, 'from');
      const to = str(record, 'to');
      const move = from && to ? `${from} → ${to}` : from || to;
      return [move, str(record, 'note')].filter(Boolean).join(' · ');
    }
    default:
      return summarizeToolArgs(args, 80);
  }
}

function pickVerb(verbs: PhaseVerbs, phase: ToolPhase): string {
  if (phase === 'running') return verbs[0];
  if (phase === 'failed') return verbs[2];
  return verbs[1];
}

export function toolLineLabel(
  card: Pick<ToolCard, 'name' | 'args' | 'completed' | 'isError' | 'steered'>,
): ToolLineLabel {
  const label = phaseLabel(card);
  // "Ran" or "Edited" would claim a steered call happened.
  if (!card.steered) return label;
  return { ...label, verb: card.steered === 'skipped' ? 'Skipped' : 'Interrupted' };
}

function phaseLabel(card: Pick<ToolCard, 'name' | 'args' | 'completed' | 'isError'>): ToolLineLabel {
  const phase = toolPhase(card);

  if (SUBAGENT_TOOLS.has(card.name)) {
    const record = parseArgs(card.args);
    const target = str(record, 'Role', 'role', 'name', 'agent', 'description', 'prompt', 'Prompt');
    return {
      verb: pickVerb(['Running agent', 'Ran agent', 'Agent failed'], phase),
      target: truncateText(target, 64),
      icon: 'subagent',
      mono: false,
    };
  }

  const { name, args } = canonicalTool(card.name, card.args);

  if (name === 'call_mcp_tool' || name.startsWith('mcp__')) {
    const record = parseArgs(args);
    const { server, tool } = mcpParts(name, record);
    const target = [server, tool].filter(Boolean).join('/');
    return {
      verb: pickVerb(['Running', 'Ran', "Couldn't run"], phase),
      target: target || card.name,
      icon: 'mcp',
      mono: true,
    };
  }

  const spec = TOOL_SPECS[name];
  if (!spec) {
    return {
      verb: card.name,
      target: summarizeToolArgs(args, 80),
      icon: 'other',
      mono: false,
    };
  }

  return {
    verb: pickVerb(spec.verbs, phase),
    target: extractTarget(name, args),
    icon: spec.icon,
    mono: spec.mono,
  };
}

type RunCategory =
  | 'read'
  | 'edit'
  | 'write'
  | 'shell'
  | 'search'
  | 'list'
  | 'fetch'
  | 'todo'
  | 'mcp'
  | 'other';

function classifyForRun(rawName: string, rawArgs: unknown): RunCategory {
  if (rawName === 'call_mcp_tool' || rawName.startsWith('mcp__')) return 'mcp';
  const { name } = canonicalTool(rawName, rawArgs);
  switch (name) {
    case 'read':
      return 'read';
    case 'edit':
    case 'multiedit':
    case 'str_replace':
    case 'replace':
    case 'patch':
    case 'apply_patch':
      return 'edit';
    case 'write':
    case 'create':
    case 'create_file':
      return 'write';
    case 'shell':
    case 'bash':
      return 'shell';
    case 'grep':
    case 'glob':
    case 'web_search':
    case 'websearch':
      return 'search';
    case 'ls':
    case 'list':
      return 'list';
    case 'web_fetch':
    case 'webfetch':
    case 'web_crawl':
    case 'web_screenshot':
      return 'fetch';
    case 'todo':
    case 'todowrite':
    case 'todoread':
      return 'todo';
    default:
      return 'other';
  }
}

function plural(n: number, singular: string, pluralWord = `${singular}s`): string {
  return `${n} ${n === 1 ? singular : pluralWord}`;
}

function formatRunPart(cat: RunCategory, count: number, live: boolean): string {
  switch (cat) {
    case 'read':
      return `${live ? 'reading' : 'read'} ${plural(count, 'file')}`;
    case 'edit':
      return `${live ? 'editing' : 'edited'} ${plural(count, 'file')}`;
    case 'write':
      return `${live ? 'writing' : 'wrote'} ${plural(count, 'file')}`;
    case 'shell':
      return `${live ? 'running' : 'ran'} ${plural(count, 'command')}`;
    case 'search':
      return `${live ? 'searching' : 'searched'} ${plural(count, 'time')}`;
    case 'list':
      return `${live ? 'listing' : 'listed'} ${plural(count, 'dir')}`;
    case 'fetch':
      return `${live ? 'fetching' : 'fetched'} ${plural(count, 'page')}`;
    case 'todo':
      return live ? 'updating the plan' : 'updated the plan';
    case 'mcp':
      return `${live ? 'running' : 'ran'} ${plural(count, 'MCP call')}`;
    case 'other':
      return `${live ? 'running' : 'ran'} ${plural(count, 'step')}`;
  }
}

/**
 * Summarize a sequence of tool cards as a run sentence:
 * - completed: `"Read 2 files, edited 1 file"`
 * - live (any incomplete card): `"Reading 1 file…"`
 */
export function runSentence(
  cards: Pick<ToolCard, 'name' | 'args' | 'completed'>[],
): string {
  if (cards.length === 0) return '';
  const live = cards.some((c) => !c.completed);
  const counts = new Map<RunCategory, number>();
  const order: RunCategory[] = [];

  for (const card of cards) {
    if (live && card.completed) continue;
    const cat = classifyForRun(card.name, card.args);
    if (!counts.has(cat)) order.push(cat);
    counts.set(cat, (counts.get(cat) ?? 0) + 1);
  }

  // Fallback if live was somehow true with no incomplete cards (cannot happen, but safe)
  const parts = order.map((cat) => formatRunPart(cat, counts.get(cat)!, live));
  if (parts.length === 0) return '';
  const joined = parts.join(', ');
  const capitalized = joined.charAt(0).toUpperCase() + joined.slice(1);
  return live ? `${capitalized}…` : capitalized;
}
