// `@` mention parsing and filtering, ported from the TUI so the composer
// inserts exactly the tokens the daemon recognises:
// - crates/mahcode-core/src/mentions.rs        (active_skill_mention)
// - crates/mahcode-tui/src/widgets/skills.rs   (filter_skills ranking)
// - crates/mahcode-tui/src/app_skills.rs       (`@name ` insertion)
//
// Offsets are UTF-16 code-unit indices, matching `textarea.selectionStart`.

import type { CatalogSource } from '../api/types';

/** An `@token` under the caret. */
export interface Mention {
  /** Index of the `@`. */
  start: number;
  /** Index just past the token. */
  end: number;
  /** Text after `@` (possibly empty while completing). */
  query: string;
}

export type MentionKind = 'skill' | 'agent' | 'file' | 'dir';

export interface MentionItem {
  kind: MentionKind;
  name: string;
  description: string;
  source?: CatalogSource;
}

const NAME_CHAR = /^[A-Za-z0-9_-]$/;
const WORD_CHAR = /^[\p{L}\p{N}_]$/u;

const isNameChar = (ch: string) => NAME_CHAR.test(ch);
const isPathChar = (ch: string) => !/\s/.test(ch) && ch !== '@';

/** Last code point before `index` (surrogate-pair aware). */
function charBefore(text: string, index: number): string | undefined {
  if (index <= 0) return undefined;
  const low = text.charCodeAt(index - 1);
  if (low >= 0xdc00 && low <= 0xdfff && index >= 2) return text.slice(index - 2, index);
  return text[index - 1];
}

function findActiveMention(text: string, cursor: number, isChar: (ch: string) => boolean): Mention | null {
  if (cursor <= 0 || cursor > text.length) return null;
  const start = text.lastIndexOf('@', cursor - 1);
  if (start < 0) return null;
  const before = charBefore(text, start);
  if (before !== undefined && (WORD_CHAR.test(before) || before === '.')) return null;
  let end = cursor;
  while (end < text.length && isChar(text[end]!)) end += 1;
  const query = text.slice(start + 1, end);
  for (const ch of query) if (!isChar(ch)) return null;
  return { start, end, query };
}

/**
 * The `@` token containing `cursor`, excluding e-mail addresses and tokens
 * glued to a preceding word or `.` (same rules as `active_skill_mention`).
 */
export function activeMention(text: string, cursor: number): Mention | null {
  return findActiveMention(text, cursor, isNameChar);
}

/**
 * The `@` path token containing `cursor`, accepting any non-whitespace
 * character except `@` (same e-mail/word-glue exclusion rules as `activeMention`).
 */
export function activePathMention(text: string, cursor: number): Mention | null {
  return findActiveMention(text, cursor, isPathChar);
}

function isSubsequence(query: string, name: string): boolean {
  let at = 0;
  for (const ch of query) {
    at = name.indexOf(ch, at);
    if (at < 0) return false;
    at += 1;
  }
  return true;
}

/** Prefix, then substring, then subsequence matches; ties by name (TUI `filter_skills`). */
export function filterMentions<T extends { name: string }>(items: readonly T[], query: string): T[] {
  const needle = query.toLowerCase();
  const ranked: { rank: number; lower: string; item: T }[] = [];
  for (const item of items) {
    const lower = item.name.toLowerCase();
    const rank = lower.startsWith(needle) ? 0 : lower.includes(needle) ? 1 : isSubsequence(needle, lower) ? 2 : -1;
    if (rank >= 0) ranked.push({ rank, lower, item });
  }
  const cmp = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);
  ranked.sort((a, b) => a.rank - b.rank || cmp(a.lower, b.lower) || cmp(a.item.name, b.item.name));
  return ranked.map((entry) => entry.item);
}

/** Skills first, then agents; each section ranked independently. */
export function mentionMatches(items: readonly MentionItem[], query: string): MentionItem[] {
  const skills = filterMentions(items.filter((item) => item.kind === 'skill'), query);
  const agents = filterMentions(items.filter((item) => item.kind === 'agent'), query);
  return [...skills, ...agents];
}

/**
 * Replace the token with `@name` (or `@"path with space"` / `@dir/` for files and dirs).
 * Returns the updated buffer and caret position.
 */
export function applyMention(
  text: string,
  mention: Mention,
  target: string | Pick<MentionItem, 'kind' | 'name'>,
): { text: string; cursor: number } {
  const kind: MentionKind = typeof target === 'string' ? 'skill' : target.kind;
  const name = typeof target === 'string' ? target : target.name;
  const tail = text.slice(mention.end);

  if (kind === 'dir') {
    const dirPath = name.endsWith('/') ? name : `${name}/`;
    const head = `${text.slice(0, mention.start)}@${dirPath}`;
    return { text: head + tail, cursor: head.length };
  }

  const formatted = kind === 'file' && /\s/.test(name) ? `"${name}"` : name;
  const head = `${text.slice(0, mention.start)}@${formatted}`;
  if (tail.startsWith(' ')) return { text: head + tail, cursor: head.length + 1 };
  return { text: `${head} ${tail}`, cursor: head.length + 1 };
}

/** The two catalog calls `loadMentionCatalog` needs (an `ApiClient` subset). */
export interface MentionCatalogApi {
  listSkills(sessionId: string): Promise<{ name: string; description: string; source: CatalogSource }[]>;
  listAgents(sessionId: string): Promise<{ name: string; description: string; source: CatalogSource }[]>;
}

/** Skills and agents for a session's project; one failing list does not hide the other. */
export async function loadMentionCatalog(api: MentionCatalogApi, sessionId: string): Promise<MentionItem[]> {
  const [skills, agents] = await Promise.allSettled([api.listSkills(sessionId), api.listAgents(sessionId)]);
  if (skills.status === 'rejected' && agents.status === 'rejected') throw skills.reason;
  const items: MentionItem[] = [];
  if (skills.status === 'fulfilled') {
    for (const s of skills.value ?? []) items.push({ kind: 'skill', name: s.name, description: s.description, source: s.source });
  }
  if (agents.status === 'fulfilled') {
    for (const a of agents.value ?? []) items.push({ kind: 'agent', name: a.name, description: a.description, source: a.source });
  }
  return items;
}
