// Pure helpers for subagent (`subagent` / `spawn_agent`) transcript rows and
// the read-only child-session overlay stack.

import { createContext } from 'react';
import type { ChildStatus, ToolCard } from '../../../session/state';
import { parseArgs } from './fileChanges';

export interface ChildRef {
  sessionId: string;
  agent?: string;
  /** Status known to the opener; the overlay refines it from the child record. */
  status?: ChildStatus;
  /**
   * `attached` for a session created by the `create_session` tool (a full
   * top-level session, not a subagent child). Absent means `subagent`.
   */
  kind?: 'subagent' | 'attached';
}

/** Opens a child session in the read-only overlay; null where no overlay is mounted. */
export const OpenChildContext = createContext<((ref: ChildRef) => void) | null>(null);

function firstString(record: Record<string, unknown> | null, keys: string[]): string {
  for (const key of keys) {
    const value = record?.[key];
    if (typeof value === 'string' && value.trim()) return value.replace(/\s+/g, ' ').trim();
  }
  return '';
}

/** Agent display name and a one-line task description. */
export function subagentLabel(card: ToolCard): { agent: string; task: string } {
  const record = parseArgs(card.args);
  const agent =
    card.child?.agent ||
    firstString(record, ['Role', 'role', 'display_name', 'name', 'agent', 'subagent_type', 'TypeName', 'type_name']) ||
    'agent';
  const task = firstString(record, ['description', 'prompt', 'task', 'Prompt']);
  return { agent, task };
}

export function subagentState(card: ToolCard): ChildStatus {
  if (card.isError || card.child?.status === 'failed') return 'failed';
  if (card.child?.status === 'unknown') return 'unknown';
  if (!card.completed || card.child?.status === 'running') return 'running';
  return 'completed';
}

/** Elapsed ms: live while running, final duration once finished; null when unknown. */
export function subagentElapsed(card: ToolCard, now: number): number | null {
  const child = card.child;
  if (!child) return null;
  if (child.startedAt !== undefined) {
    if (child.endedAt !== undefined) return Math.max(0, child.endedAt - child.startedAt);
    if (subagentState(card) === 'running') return Math.max(0, now - child.startedAt);
  }
  return child.durationMs ?? null;
}

/** What a click on a subagent row opens; null until the child session is known. */
export function childRefFor(card: ToolCard): ChildRef | null {
  const sessionId = card.child?.sessionId;
  if (!sessionId) return null;
  return { sessionId, agent: subagentLabel(card).agent, status: subagentState(card) };
}

/** Open `ref` from the overlay level `depth` (-1 = the main transcript): replaces deeper levels. */
export function openChildAt(stack: ChildRef[], depth: number, ref: ChildRef): ChildRef[] {
  const base = stack.slice(0, Math.max(0, depth + 1));
  if (base[base.length - 1]?.sessionId === ref.sessionId) return base;
  return [...base, ref];
}

/** Esc / back: drop the top overlay. */
export function popChild(stack: ChildRef[]): ChildRef[] {
  return stack.slice(0, -1);
}

export function isCloseKey(event: { key: string; defaultPrevented?: boolean }): boolean {
  return event.key === 'Escape' && !event.defaultPrevented;
}
