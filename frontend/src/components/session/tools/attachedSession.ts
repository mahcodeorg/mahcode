// Helpers for sessions an agent spawns with the `create_session` tool
// (`parent_session_id` → the new session's `owner_session_id`). Such a session
// is a full top-level session shown as a compact row where it was created and
// opened read-only in the same overlay as a subagent.

import { createContext } from 'react';
import type { SessionRecord, SessionStatus } from '../../../api/types';
import type { ChildStatus, ToolCard } from '../../../session/state';
import { parseArgs } from './fileChanges';
import type { ChildRef } from './subagent';

const TOOL = 'create_session';
/** `"id":"<uuid>"` (also inside escaped JSON), `session_id` as a fallback key. */
const ID_JSON =
  /\\?"(?:id|session_id)\\?"\s*:\s*\\?"([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})"/i;

/**
 * True for mahcode's `create_session` tool, including the names an MCP client
 * exposes it under (`mcp__<server>__create_session`, `<server>/create_session`,
 * `<server>.create_session`).
 */
export function isCreateSessionTool(name: string): boolean {
  const raw = name.trim();
  if (!raw) return false;
  if (raw === TOOL) return true;
  if (raw.startsWith('mcp__') && raw.endsWith(`__${TOOL}`) && raw.length > 'mcp__'.length + TOOL.length + 2) {
    return true;
  }
  if (raw.endsWith(`/${TOOL}`) && raw.length > TOOL.length + 1) return true;
  if (raw.endsWith(`.${TOOL}`) && raw.length > TOOL.length + 1) return true;
  return false;
}

function asObject(value: unknown): Record<string, unknown> | null {
  return value && typeof value === 'object' && !Array.isArray(value) ? (value as Record<string, unknown>) : null;
}

function tryJson(text: string): unknown {
  try {
    return JSON.parse(text) as unknown;
  } catch {
    return null;
  }
}

function hasId(object: Record<string, unknown>): boolean {
  return typeof object.id === 'string' || typeof object.session_id === 'string';
}

/** A record inside an MCP `content` payload: its text items carry JSON strings. */
function fromEnvelope(value: Record<string, unknown> | unknown[]): Record<string, unknown> | null {
  const items = Array.isArray(value) ? value : Array.isArray(value.content) ? value.content : [];
  for (const item of items) {
    const text = asObject(item)?.text;
    if (typeof text !== 'string') continue;
    const parsed = sessionRecordFromOutput(text);
    if (parsed) return parsed;
  }
  return Array.isArray(value) ? null : hasId(value) ? value : null;
}

/**
 * The created session record embedded in a tool output. Tolerates a plain JSON
 * record, a JSON document wrapped in surrounding text, and MCP content
 * envelopes; null when nothing parseable is there.
 */
export function sessionRecordFromOutput(output: string | null | undefined): Record<string, unknown> | null {
  if (!output) return null;
  const text = output.trim();
  if (!text) return null;
  const direct = tryJson(text);
  if (Array.isArray(direct)) {
    const fromArray = fromEnvelope(direct);
    if (fromArray) return fromArray;
  }
  const object = asObject(direct);
  if (object) {
    const fromObject = fromEnvelope(object);
    if (fromObject) return fromObject;
  }
  // A JSON document embedded in prose or in an MCP text wrapper.
  const start = text.indexOf('{');
  const end = text.lastIndexOf('}');
  if (start >= 0 && end > start) {
    const embedded = asObject(tryJson(text.slice(start, end + 1)));
    const fromEmbedded = embedded ? fromEnvelope(embedded) : null;
    if (fromEmbedded) return fromEmbedded;
  }
  return null;
}

function text(value: unknown): string | null {
  return typeof value === 'string' && value.trim() ? value.replace(/\s+/g, ' ').trim() : null;
}

/** Id of the created session (`id`, falling back to `session_id`); null when unknown. */
export function createSessionId(output: string | null | undefined): string | null {
  const record = sessionRecordFromOutput(output);
  const id = text(record?.id) ?? text(record?.session_id);
  if (id) return id;
  if (!output) return null;
  return ID_JSON.exec(output)?.[1] ?? null;
}

/** Transcript state of a session record, in the subagent row vocabulary. */
export function childStatusForSession(status: SessionStatus | null | undefined): ChildStatus | undefined {
  switch (status) {
    case 'running':
      return 'running';
    case 'faulted':
      return 'failed';
    case 'completed':
    case 'idle':
      return 'completed';
    default:
      return undefined;
  }
}

export interface AttachedSessionInfo {
  /** Null until the call returned a session id (still pending or failed). */
  id: string | null;
  title: string;
  agent: string | null;
  model: string | null;
  state: ChildStatus;
}

function stateFor(
  card: ToolCard,
  live: SessionRecord | null,
  record: Record<string, unknown> | null,
  id: string | null,
): ChildStatus {
  const liveState = childStatusForSession(live?.status);
  if (liveState) return liveState;
  if (card.isError) return 'failed';
  if (!card.completed) return 'running';
  const recorded = childStatusForSession(text(record?.status) as SessionStatus | null);
  if (recorded) return recorded;
  return id ? 'completed' : 'unknown';
}

/**
 * Row label, model and state for a `create_session` call. Arguments win over
 * the returned record; the live session list (when it already has the session)
 * provides the freshest status.
 */
export function attachedSessionInfo(card: ToolCard, sessions?: readonly SessionRecord[] | null): AttachedSessionInfo {
  const args = parseArgs(card.args);
  const record = sessionRecordFromOutput(card.output);
  const id = createSessionId(card.output);
  const live = id ? (sessions?.find((s) => s.id === id) ?? null) : null;
  return {
    id,
    title: text(args?.title) ?? text(live?.title) ?? text(record?.title) ?? 'Session',
    agent: text(live?.agent) ?? text(record?.agent),
    model: text(args?.model) ?? text(live?.selected_model) ?? text(record?.selected_model),
    state: stateFor(card, live, record, id),
  };
}

/** What a click on the row opens; null while the session id is unknown. */
export function attachedSessionRef(card: ToolCard, sessions?: readonly SessionRecord[] | null): ChildRef | null {
  const info = attachedSessionInfo(card, sessions);
  if (!info.id) return null;
  return { sessionId: info.id, agent: info.title, status: info.state, kind: 'attached' };
}

export interface AttachedSessionsValue {
  /** Sessions known to the workspace; a created one appears here on its event. */
  sessions: readonly SessionRecord[];
  open: (ref: ChildRef) => void;
}

/** Live session list + overlay opener for the transcript's session rows. */
export const AttachedSessionsContext = createContext<AttachedSessionsValue | null>(null);

/**
 * Click behaviour of a session row: open the session in the overlay when the
 * id is known and an overlay host is mounted, else expand the raw call.
 */
export function attachedRowClick(
  host: AttachedSessionsValue | null,
  ref: ChildRef | null,
  toggle: () => void,
): void {
  if (host && ref) host.open(ref);
  else toggle();
}
