// Quiet one-line tool labels ("Read src/a.rs", "Searched **/*.md"), the web
// counterpart of the TUI's compact `tool · action · subject` rows.

import { summarizeToolArgs } from '../../../lib/format';
import { argPath, parseArgs, shortPath } from './fileChanges';
import { canonicalTool } from './canonical';
import { toolSummary } from './registry';

export interface QuietLabel {
  /** Past tense when finished, present participle while running. */
  verb: string;
  subject: string;
  /** Render the subject in monospace (paths, commands, patterns). */
  mono: boolean;
}

type Verbs = [done: string, active: string];

const VERBS: Record<string, Verbs> = {
  read: ['Read', 'Reading'],
  glob: ['Searched', 'Searching'],
  grep: ['Searched', 'Searching'],
  ls: ['Listed', 'Listing'],
  list: ['Listed', 'Listing'],
  agents: ['Looked up agents', 'Looking up agents'],
  skill: ['Loaded skill', 'Loading skill'],
  web_fetch: ['Fetched', 'Fetching'],
  webfetch: ['Fetched', 'Fetching'],
  web_search: ['Searched web', 'Searching web'],
  websearch: ['Searched web', 'Searching web'],
  web_crawl: ['Crawled', 'Crawling'],
  web_screenshot: ['Captured', 'Capturing'],
  todo: ['Updated todos', 'Updating todos'],
  todowrite: ['Updated todos', 'Updating todos'],
  todoread: ['Read todos', 'Reading todos'],
  shell: ['Ran', 'Running'],
  bash: ['Ran', 'Running'],
  question: ['Asked', 'Asking'],
  child_sessions: ['Checked subagents', 'Checking subagents'],
  edit: ['Edited', 'Editing'],
  write: ['Wrote', 'Writing'],
  patch: ['Patched', 'Patching'],
  apply_patch: ['Patched', 'Patching'],
  session_migration: ['Switched', 'Switching'],
};

const PROSE_SUBJECT = new Set(['question', 'web_search', 'websearch', 'agents', 'skill', 'session_migration']);

function str(record: Record<string, unknown> | null, ...keys: string[]): string {
  for (const key of keys) {
    const value = record?.[key];
    if (typeof value === 'string' && value.trim()) return value.replace(/\s+/g, ' ').trim();
  }
  return '';
}

function subjectFor(name: string, args: unknown): string {
  const record = parseArgs(args);
  switch (name) {
    case 'read': {
      const summary = toolSummary(name, args);
      const path = record ? argPath(record) : '';
      return path ? summary.replace(path, shortPath(path)) : summary;
    }
    case 'edit':
    case 'write':
    case 'patch':
    case 'ls':
    case 'list': {
      const path = record ? argPath(record) : '';
      return path ? shortPath(path) : '';
    }
    case 'agents':
      return str(record, 'pattern', 'query', 'name');
    case 'skill':
      return str(record, 'name', 'skill');
    case 'todo':
    case 'todowrite': {
      const todos = record?.todos;
      return Array.isArray(todos) ? `${todos.length} item${todos.length === 1 ? '' : 's'}` : '';
    }
    case 'child_sessions':
      return str(record, 'action', 'child_session_id');
    case 'session_migration': {
      const from = str(record, 'from');
      const to = str(record, 'to');
      const move = from && to ? `${from} → ${to}` : from || to;
      return [move, str(record, 'note')].filter(Boolean).join(' · ');
    }
    default:
      return toolSummary(name, args);
  }
}

/** Label for a quiet tool row. Unknown tools show their raw name as the verb. */
export function quietLabel(rawName: string, rawArgs: unknown, running: boolean): QuietLabel {
  const { name, args } = canonicalTool(rawName, rawArgs);
  const verbs = VERBS[name];
  const verb = verbs ? verbs[running ? 1 : 0] : name;
  const subject = verbs ? subjectFor(name, args) : summarizeToolArgs(args);
  return { verb, subject, mono: !PROSE_SUBJECT.has(name) && Boolean(verbs) };
}
