// Pure view-model for the session Overview card: MCP server status rows,
// session edit totals, subagent entries, layout mode and collapse persistence.

import type { McpServerStatus, SessionRecord, SessionStatus } from '../api/types';
import type { DiffStats } from '../lib/diff';
import { cleanModelName, parseModelEffort } from '../lib/models';
import { canonicalTool } from '../components/session/tools/canonical';
import { toolDiffFor, type FileDiffModel, type ToolDiff } from '../components/session/tools/fileChanges';
import { childRefFor, subagentLabel, subagentState, type ChildRef } from '../components/session/tools/subagent';
import { SUBAGENT_TOOLS, type ChildStatus, type ToolCard, type TranscriptItem } from './state';

// ---------------------------------------------------------------------------
// MCP servers
// ---------------------------------------------------------------------------

export type McpKind = 'connected' | 'connecting' | 'idle' | 'blocked' | 'failed' | 'disabled';

export interface McpRow {
  name: string;
  source: string;
  kind: McpKind;
  /** Discovered tool count for connected servers. */
  tools: number | null;
  /** Short muted meta text: `12 tools`, `failed`, `needs trust`, `not started`, `disabled`. */
  meta: string;
  /** Full daemon status text (error detail for failed servers). */
  detail: string;
}

const TOOLS_RE = /discovered\s+(\d+)\s+tools?/i;

/** Maps the daemon's free-text status (mcp_client/mod.rs, config.rs) to a dot color and meta label. */
export function mcpRow(status: McpServerStatus): McpRow {
  const text = status.status.trim();
  const lower = text.toLowerCase();
  const base = { name: status.name, source: status.source, detail: text, tools: null };
  if (lower.startsWith('connected')) {
    const match = TOOLS_RE.exec(text);
    const tools = match ? Number(match[1]) : null;
    return { ...base, kind: 'connected', tools, meta: tools === null ? 'connected' : `${tools} tool${tools === 1 ? '' : 's'}` };
  }
  if (lower === 'not started' || lower === 'idle') return { ...base, kind: 'idle', meta: 'not started' };
  if (lower.startsWith('blocked')) return { ...base, kind: 'blocked', meta: 'needs trust' };
  if (lower.startsWith('shadowed')) return { ...base, kind: 'disabled', meta: 'shadowed' };
  if (lower.startsWith('skipped')) return { ...base, kind: 'disabled', meta: lower.includes('this mahcode daemon') ? 'this daemon' : 'skipped' };
  if (lower === 'disabled' || lower.includes('discovery is disabled')) return { ...base, kind: 'disabled', meta: 'disabled' };
  if (lower.startsWith('connecting')) return { ...base, kind: 'connecting', meta: 'connecting' };
  return { ...base, kind: 'failed', meta: 'failed' };
}

/** Enabled servers come first in the compact list; disabled/shadowed only show under "See all". */
export function isEnabledRow(row: McpRow): boolean {
  return row.kind !== 'disabled';
}

export const MCP_COMPACT_LIMIT = 4;

export interface McpListView {
  rows: McpRow[];
  /** Total configured servers (including disabled), for "See all (N)". */
  total: number;
  connected: number;
  enabled: number;
  /** Enabled servers not yet started (no discovery has run). */
  idle: number;
  failed: number;
  blocked: number;
  connecting: number;
  /** True when some servers are hidden from the compact list. */
  hasMore: boolean;
}

/** Compact list: first `limit` enabled servers; expanded: every server, enabled first. */
export function mcpListView(statuses: McpServerStatus[], expanded: boolean, limit = MCP_COMPACT_LIMIT): McpListView {
  const all = statuses.map(mcpRow);
  const enabled = all.filter(isEnabledRow);
  const ordered = [...enabled, ...all.filter((r) => !isEnabledRow(r))];
  const compact = enabled.slice(0, limit);
  return {
    rows: expanded ? ordered : compact,
    total: all.length,
    connected: all.filter((r) => r.kind === 'connected').length,
    enabled: enabled.length,
    idle: all.filter((r) => r.kind === 'idle').length,
    failed: all.filter((r) => r.kind === 'failed').length,
    blocked: all.filter((r) => r.kind === 'blocked').length,
    connecting: all.filter((r) => r.kind === 'connecting').length,
    hasMore: compact.length < all.length,
  };
}

// ---------------------------------------------------------------------------
// Changes
// ---------------------------------------------------------------------------

export interface SessionChanges extends DiffStats {
  /** Number of file-mutating tool calls counted. */
  edits: number;
  /** callId of the most recent counted edit (jump target). */
  lastCallId: string | null;
}

export interface FileChangeEntry extends DiffStats {
  path: string;
  edits: number;
  lastCallId: string;
  diffs: FileDiffModel[];
}

// Tool cards are immutable once completed, so their parsed diffs are memoized.
const diffCache = new WeakMap<ToolCard, ToolDiff | null>();

function cardDiff(card: ToolCard): ToolDiff | null {
  if (diffCache.has(card)) return diffCache.get(card) ?? null;
  const tool = canonicalTool(card.name, card.args);
  const diff = toolDiffFor(tool.name, tool.args);
  diffCache.set(card, diff);
  return diff;
}

/** Sums +/- lines over completed, successful edit/write/patch calls already in the transcript. */
export function sessionChanges(items: TranscriptItem[]): SessionChanges {
  const out: SessionChanges = { added: 0, removed: 0, edits: 0, lastCallId: null };
  for (const item of items) {
    if (item.kind !== 'assistant') continue;
    for (const card of item.tools) {
      if (!card.completed || card.isError || card.steered) continue;
      const diff = cardDiff(card);
      if (!diff) continue;
      out.added += diff.stats.added;
      out.removed += diff.stats.removed;
      out.edits += 1;
      out.lastCallId = card.callId;
    }
  }
  return out;
}

/** Aggregates per-file +/- line stats and diff models over completed, successful edits. */
export function sessionFileChanges(items: TranscriptItem[]): FileChangeEntry[] {
  const byPath = new Map<string, FileChangeEntry>();
  for (const item of items) {
    if (item.kind !== 'assistant') continue;
    for (const card of item.tools) {
      if (!card.completed || card.isError || card.steered) continue;
      const diff = cardDiff(card);
      if (!diff) continue;
      for (const file of diff.files) {
        const key = file.path || '(unknown file)';
        const existing = byPath.get(key);
        if (existing) {
          existing.added += file.stats.added;
          existing.removed += file.stats.removed;
          existing.edits += 1;
          existing.lastCallId = card.callId;
          existing.diffs.push(file);
        } else {
          byPath.set(key, {
            path: key,
            added: file.stats.added,
            removed: file.stats.removed,
            edits: 1,
            lastCallId: card.callId,
            diffs: [file],
          });
        }
      }
    }
  }
  return Array.from(byPath.values());
}

// ---------------------------------------------------------------------------
// Subagents
// ---------------------------------------------------------------------------

export interface SubagentEntry {
  callId: string;
  agent: string;
  task: string;
  state: ChildStatus;
  /** Null until the child session id is known (cannot be opened yet). */
  ref: ChildRef | null;
}

/** Subagent spawns in transcript order, newest last. */
export function subagentEntries(items: TranscriptItem[]): SubagentEntry[] {
  const out: SubagentEntry[] = [];
  for (const item of items) {
    if (item.kind !== 'assistant') continue;
    for (const card of item.tools) {
      if (!SUBAGENT_TOOLS.has(card.name)) continue;
      const { agent, task } = subagentLabel(card);
      out.push({ callId: card.callId, agent, task, state: subagentState(card), ref: childRefFor(card) });
    }
  }
  return out;
}

// ---------------------------------------------------------------------------
// Attached sessions
// ---------------------------------------------------------------------------

export type AttachedSessionState = 'running' | 'idle' | 'failed' | 'completed';

export interface AttachedSessionEntry {
  id: string;
  title: string;
  agent: string;
  state: AttachedSessionState;
  model: string | null;
  createdAt: string;
}

function attachedSessionState(status: SessionStatus): AttachedSessionState {
  if (status === 'running') return 'running';
  if (status === 'faulted') return 'failed';
  if (status === 'completed') return 'completed';
  return 'idle';
}

/** Short display label for a session's `selected_model`. */
export function shortModelLabel(selectedModel: string | null | undefined): string | null {
  if (!selectedModel) return null;
  const { baseId } = parseModelEffort(selectedModel);
  const base = baseId || selectedModel;
  return cleanModelName(base.split('/').slice(1).join('/') || base);
}

/** Attached sessions owned by `ownerId` (excluding archived), in created order (oldest first). */
export function attachedSessionEntries(sessions: readonly SessionRecord[], ownerId: string): AttachedSessionEntry[] {
  const owned = sessions.filter((s) => s.owner_session_id === ownerId && !s.archived_at);
  owned.sort((a, b) => {
    const ta = Date.parse(a.created_at);
    const tb = Date.parse(b.created_at);
    const na = Number.isNaN(ta) ? 0 : ta;
    const nb = Number.isNaN(tb) ? 0 : tb;
    return na - nb;
  });
  return owned.map((s) => ({
    id: s.id,
    title: s.title?.trim() || s.agent || 'Untitled session',
    agent: s.agent,
    state: attachedSessionState(s.status),
    model: shortModelLabel(s.selected_model),
    createdAt: s.created_at,
  }));
}

// ---------------------------------------------------------------------------
// Layout and persistence
// ---------------------------------------------------------------------------

/** Transcript content max width (Tailwind `max-w-3xl`). */
export const TRANSCRIPT_MAX = 768;
export const CARD_WIDTH = 264;
export const BOT_CARD_WIDTH = 340;
export const COLLAPSED_WIDTH = 132;
const GAP = 16;

export type OverviewMode = 'floating' | 'popover';

/** Floating in the right gutter when the session column can fit the transcript beside the card. */
export function overviewMode(columnWidth: number): OverviewMode {
  return columnWidth >= TRANSCRIPT_MAX + CARD_WIDTH + GAP * 3 ? 'floating' : 'popover';
}

/**
 * Right inset the transcript scroller needs so the chat centers between the
 * sidebar and the floating Overview card's left edge.
 */
export function transcriptInset(_columnWidth: number, cardWidth: number): number {
  return cardWidth + GAP * 2;
}

export const COLLAPSE_KEY = 'mahcode.overview.collapsed';

type KeyValue = Pick<Storage, 'getItem' | 'setItem'>;

export function readCollapsed(store: KeyValue | null): boolean {
  try {
    return store?.getItem(COLLAPSE_KEY) === '1';
  } catch {
    return false;
  }
}

export function writeCollapsed(store: KeyValue | null, collapsed: boolean): void {
  try {
    store?.setItem(COLLAPSE_KEY, collapsed ? '1' : '0');
  } catch {
    /* storage blocked */
  }
}

export const MCP_OPEN_KEY = 'mahcode.overview.mcp.open';

/** MCP servers stay folded unless the user opened them before. */
export function readMcpOpen(store: KeyValue | null): boolean {
  try {
    return store?.getItem(MCP_OPEN_KEY) === '1';
  } catch {
    return false;
  }
}

export function writeMcpOpen(store: KeyValue | null, open: boolean): void {
  try {
    store?.setItem(MCP_OPEN_KEY, open ? '1' : '0');
  } catch {
    /* storage blocked */
  }
}

export const PROCESSES_OPEN_KEY = 'mahcode.overview.processes.open';

/** Background processes stay collapsed unless the user opened them before. */
export function readProcessesOpen(store: KeyValue | null): boolean {
  try {
    return store?.getItem(PROCESSES_OPEN_KEY) === '1';
  } catch {
    return false;
  }
}

export function writeProcessesOpen(store: KeyValue | null, open: boolean): void {
  try {
    store?.setItem(PROCESSES_OPEN_KEY, open ? '1' : '0');
  } catch {
    /* storage blocked */
  }
}
