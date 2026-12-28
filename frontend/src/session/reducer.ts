// Pure reducer applying daemon events and local actions to a session's
// transcript. Behavior mirrors crates/mahcode-tui/src/app_events.rs.

import type { MessageRecord, ServerMessage, SessionRecord, SessionStatus, SystemEvent } from '../api/types';
import { nextPhase } from './activity';
import { contextTokensOf } from './contextTokens';
import { hydrateSession, prependHistory, trimHistory } from './hydrate';
import { mergeResync } from './resync';
import {
  addUsage,
  backgroundChildId,
  initialSessionState,
  isWaiting,
  SUBAGENT_TOOLS,
  type AssistantItem,
  type ChildLink,
  type ChildStatus,
  type NoticeItem,
  type SessionViewState,
  type ToolCard,
  type TranscriptItem,
  type UserItem,
} from './state';
import { addOutput, EMPTY_PROGRESS } from './summaryProgress';
import { settleSteered } from './steering';
import { applyWaiting, clearWaiting, dropHeld, placeDelivered } from './waiting';

export type SessionAction =
  | { type: 'reset'; sessionId: string | null }
  | {
      type: 'hydrate';
      messages: MessageRecord[];
      session: SessionRecord | null;
      now: number;
      hasMore?: boolean;
      /** The fetch did not follow a (re)subscribe, so no prompts are being re-sent. */
      keepPrompts?: boolean;
    }
  | { type: 'prepend_history'; messages: MessageRecord[]; hasMore: boolean; now: number }
  | { type: 'trim_history'; keepLatest: number }
  | { type: 'event'; event: SystemEvent; now: number }
  | { type: 'server'; message: ServerMessage; now: number }
  | { type: 'local_send'; messageId: string; text: string; now: number }
  | { type: 'local_steer'; steerId: string; text: string }
  | { type: 'dequeue'; key: string; now: number }
  | { type: 'remove_queued'; key: string }
  | { type: 'question_answered'; now: number }
  | { type: 'permission_resolved'; requestId: string }
  /** Slash-command feedback shown in the transcript (TUI `TranscriptItem::System`). */
  | { type: 'local_notice'; text: string; tone?: 'info' | 'error' }
  /** `/clear`: wipe the visible transcript locally (history stays on the daemon). */
  | { type: 'local_clear' }
  /** `/compact` was sent: show the run indicator until the daemon reports idle. */
  | { type: 'local_compact'; now: number }
  /** `GET .../context` answered; `seen` is the step as it was when asked. */
  | { type: 'dismiss_compaction_steps' };

/** Session an event belongs to for routing (subagent events route to the parent). */
export function eventSessionId(event: SystemEvent): string | null {
  switch (event.type) {
    case 'subagent_spawned':
    case 'subagent_completed':
      return event.parent_session_id;
    case 'error_occurred':
      return event.session_id;
    case 'reflection_started':
    case 'reflection_finished':
    case 'session_combine_updated':
    case 'session_combine_retry':
    case 'session_combine_queued':
    case 'session_combine_removed':
    case 'workspace_created':
    case 'workspace_updated':
    case 'workspace_deleted':
    case 'ui_state_changed':
    case 'workspace_layout_changed':
    case 'usage_updated':
    case 'mailbox_changed':
    case 'bot_avatar_animate':
      return null;
    default:
      return event.session_id;
  }
}

function replaceItem(items: TranscriptItem[], index: number, item: TranscriptItem): TranscriptItem[] {
  const next = items.slice();
  next[index] = item;
  return next;
}

function pendingItem(state: SessionViewState): AssistantItem | null {
  if (state.pendingIndex === null) return null;
  const item = state.items[state.pendingIndex];
  return item?.kind === 'assistant' ? item : null;
}

function finishItem(item: AssistantItem, now: number): AssistantItem {
  return {
    ...item,
    streaming: false,
    thinkingDone: true,
    durationMs: item.durationMs ?? (item.startedAt !== null ? now - item.startedAt : null),
  };
}

/**
 * Close the streaming step, if any. Its calls may still be running: a steered
 * message or the next step does not end them.
 */
function finalizePending(state: SessionViewState, now: number): SessionViewState {
  const pending = pendingItem(state);
  if (!pending || state.pendingIndex === null) return { ...state, pendingIndex: null };
  return {
    ...state,
    items: replaceItem(state.items, state.pendingIndex, finishItem(pending, now)),
    pendingIndex: null,
  };
}

/**
 * The turn is over: close the streaming step and every call still without a
 * result. Such a call never got its `tool_completed`, so it would spin forever:
 * close it as interrupted (it may have succeeded server-side, so it is neither
 * success nor error). A background spawn has its result; its child runs on.
 */
function endTurn(state: SessionViewState, now: number): SessionViewState {
  const next = finalizePending(state, now);
  const open = (tool: ToolCard) => !tool.completed && tool.output === null;
  const items = next.items.map((item) =>
    item.kind === 'assistant' && item.tools.some(open)
      ? { ...item, tools: item.tools.map((tool) => (open(tool) ? { ...tool, completed: true, interrupted: true } : tool)) }
      : item,
  );
  return { ...next, items };
}

function startPending(state: SessionViewState, messageId: string, now: number): SessionViewState {
  const item: AssistantItem = {
    kind: 'assistant',
    key: `${messageId}-${state.seq}`,
    messageId,
    content: '',
    thinking: null,
    thinkingDone: false,
    tools: [],
    streaming: true,
    startedAt: now,
    durationMs: null,
  };
  // A message still waiting to be picked up is not part of what the model is
  // doing now: the new step goes above it, so it stays at the bottom.
  let index = state.items.length;
  while (index > 0 && isWaiting(state.items[index - 1]!)) index -= 1;
  const items = [...state.items.slice(0, index), item, ...state.items.slice(index)];
  return { ...state, items, pendingIndex: index, seq: state.seq + 1 };
}

/** Ensure there is a streaming step; optionally split a new one off the current. */
function withPending(
  state: SessionViewState,
  messageId: string,
  now: number,
  split: (pending: AssistantItem) => boolean,
): [SessionViewState, AssistantItem] {
  let next = state;
  const current = pendingItem(next);
  if (!current) next = startPending(next, messageId, now);
  else if (split(current)) next = startPending(finalizePending(next, now), messageId, now);
  return [next, pendingItem(next)!];
}

function updatePending(state: SessionViewState, item: AssistantItem): SessionViewState {
  return { ...state, items: replaceItem(state.items, state.pendingIndex!, item), retry: null };
}

function pushNotice(state: SessionViewState, notice: Omit<NoticeItem, 'kind' | 'key'>): SessionViewState {
  const item: NoticeItem = { kind: 'notice', key: `notice-${state.seq}`, ...notice };
  return { ...state, items: [...state.items, item], seq: state.seq + 1 };
}

/** Apply `fn` to the most recent tool card with `callId`, searching newest first. */
function updateTool(state: SessionViewState, callId: string, fn: (card: ToolCard) => ToolCard): SessionViewState {
  for (let i = state.items.length - 1; i >= 0; i -= 1) {
    const item = state.items[i];
    if (item?.kind !== 'assistant') continue;
    const idx = item.tools.findIndex((tool) => tool.callId === callId);
    if (idx === -1) continue;
    const tools = item.tools.slice();
    tools[idx] = fn(tools[idx]!);
    return { ...state, items: replaceItem(state.items, i, { ...item, tools }) };
  }
  return state;
}

function updateChild(state: SessionViewState, childId: string, fn: (card: ToolCard) => ToolCard): SessionViewState {
  for (let i = state.items.length - 1; i >= 0; i -= 1) {
    const item = state.items[i];
    if (item?.kind !== 'assistant') continue;
    const idx = item.tools.findIndex((tool) => tool.child?.sessionId === childId);
    if (idx === -1) continue;
    const tools = item.tools.slice();
    tools[idx] = fn(tools[idx]!);
    return { ...state, items: replaceItem(state.items, i, { ...item, tools }) };
  }
  return state;
}

/**
 * Close a running compaction and drop its progress. A no-op otherwise, so a
 * handoff or migration card is left alone.
 */
function endCompaction(state: SessionViewState): SessionViewState {
  if (!state.compacting) return state;
  return { ...state, compacting: false, compactingSince: null, summaryProgress: null };
}

function stopRunning(state: SessionViewState, now: number): SessionViewState {
  return { ...clearWaiting(endCompaction(endTurn(state, now))), running: false, turnStartedAt: null, retry: null };
}

/**
 * Apply a child session's `session_status_changed` event to the parent view.
 * Status events are broadcast globally, so the parent sees them for known
 * children: `'running'` revives a hydrated `'unknown'`/`'completed'` card, while
 * terminal statuses (`'idle'`, `'faulted'`, `'completed'`) clear the spinner.
 */
function applyChildStatus(state: SessionViewState, childId: string, status: SessionStatus, now: number): SessionViewState {
  const prior = state.subagents[childId];
  const known = prior || state.items.some((item) => item.kind === 'assistant' && item.tools.some((t) => t.child?.sessionId === childId));
  if (!known) return state;

  if (status === 'running') {
    const link: ChildLink = {
      ...(prior ?? { sessionId: childId }),
      status: 'running',
      startedAt: prior?.startedAt ?? now,
      endedAt: undefined,
    };
    const next = { ...state, subagents: { ...state.subagents, [childId]: link } };
    return updateChild(next, childId, (card) => ({
      ...card,
      child: { ...card.child, ...link },
      completed: false,
      isError: false,
    }));
  }

  if (prior && prior.status !== 'running' && prior.status !== 'unknown') return state;
  const childStatus: ChildStatus = status === 'faulted' ? 'failed' : 'completed';
  const link: ChildLink = { ...(prior ?? { sessionId: childId }), status: childStatus, endedAt: prior?.endedAt ?? now };
  const next = { ...state, subagents: { ...state.subagents, [childId]: link } };
  return updateChild(next, childId, (card) => ({
    ...card,
    child: { ...card.child, ...link },
    completed: true,
    isError: card.isError || childStatus === 'failed',
  }));
}

export function applyEvent(state: SessionViewState, event: SystemEvent, now: number): SessionViewState {
  if (state.sessionId && event.type === 'session_status_changed' && event.session_id !== state.sessionId) {
    return applyChildStatus(state, event.session_id, event.status, now);
  }
  if (!state.sessionId || eventSessionId(event) !== state.sessionId) return state;
  // Bot Context runs in the background: it never shows in the chat.
  if (
    event.type === 'bot_context_update_started' ||
    event.type === 'bot_context_progress' ||
    event.type === 'bot_context_update_finished' ||
    event.type === 'bot_context_changed' ||
    event.type === 'bot_access_changed'
  ) {
    return state;
  }
  const next = applyRoutedEvent(state, event, now);
  return { ...next, lastEventAt: now, phase: nextPhase(next.phase, event, next.running, now) };
}

/** Turn output: an automatic compaction that failed sends no completion event. */
const RESUMED_TURN_EVENTS = new Set<SystemEvent['type']>(['thinking_delta', 'token_delta', 'tool_started']);

function applyRoutedEvent(previous: SessionViewState, event: SystemEvent, now: number): SessionViewState {
  const state = RESUMED_TURN_EVENTS.has(event.type) ? endCompaction(previous) : previous;
  switch (event.type) {
    case 'thinking_delta': {
      const [next, pending] = withPending(state, event.message_id, now, (p) => p.messageId !== event.message_id || p.content.length > 0 || p.tools.length > 0);
      return updatePending(next, { ...pending, thinking: (pending.thinking ?? '') + event.delta, thinkingDone: false });
    }
    case 'token_delta': {
      if (!event.delta) return state;
      const [next, pending] = withPending(state, event.message_id, now, (p) => p.messageId !== event.message_id || p.tools.length > 0);
      return updatePending(next, { ...pending, content: pending.content + event.delta, thinkingDone: true });
    }
    case 'tool_started': {
      const [next, pending] = withPending(state, event.message_id, now, (p) => p.messageId !== event.message_id);
      const card: ToolCard = {
        callId: event.call_id,
        name: event.tool_name,
        args: event.arguments ?? null,
        output: null,
        isError: false,
        completed: false,
        startedAt: now,
      };
      const exists = pending.tools.some((tool) => tool.callId === event.call_id);
      const tools = exists ? pending.tools.map((t) => (t.callId === event.call_id ? { ...t, ...card, child: t.child, startedAt: t.startedAt ?? now, interrupted: undefined, steered: undefined } : t)) : [...pending.tools, card];
      return updatePending(next, { ...pending, tools, thinkingDone: true });
    }
    case 'tool_completed':
      return updateTool(state, event.call_id, (closed) => {
        // A result beats an earlier guess that the call would never get one.
        const card = closed.interrupted ? { ...closed, interrupted: undefined, steered: undefined } : closed;
        const output = event.output ?? card.output;
        const childId = backgroundChildId(card.name, output);
        if (childId && !event.is_error) {
          // The child may be done already: its completion came first, or this
          // result is replayed on top of hydrated history.
          const child: ChildLink = { ...card.child, ...(state.subagents[childId] ?? { status: card.child?.status ?? 'running' }), sessionId: childId };
          return { ...card, output, child, completed: child.status !== 'running', isError: child.status === 'failed' };
        }
        return settleSteered({ ...card, output, isError: event.is_error, completed: true });
      });
    case 'provider_retry': {
      let next = state;
      const pending = pendingItem(state);
      if (pending && pending.messageId === event.message_id) {
        next = updatePending(state, { ...pending, content: '', thinking: null, tools: [] });
      }
      return {
        ...next,
        running: true,
        retry: {
          attempt: event.attempt,
          maxRetries: event.max_retries,
          error: event.error,
          retryInSeconds: event.retry_in_seconds,
          at: now,
        },
      };
    }
    case 'session_status_changed':
      if (event.status === 'running') {
        return { ...state, running: true, turnStartedAt: state.turnStartedAt ?? now };
      }
      return stopRunning(state, now);
    case 'turn_completed':
      return { ...endCompaction(endTurn(state, now)), retry: null };
    case 'error_occurred':
      return pushNotice(stopRunning(state, now), { tone: 'error', text: event.message });
    case 'question_requested':
      return {
        ...stopRunning(state, now),
        question: {
          messageId: event.message_id,
          callId: event.call_id,
          question: event.question,
          options: event.options,
          multi: event.multi,
        },
      };
    case 'subagent_spawned': {
      const link: ChildLink = {
        sessionId: event.child_session_id,
        agent: event.agent,
        model: event.model_id,
        status: 'running',
        startedAt: state.subagents[event.child_session_id]?.startedAt ?? now,
      };
      const next = { ...state, subagents: { ...state.subagents, [link.sessionId]: link } };
      if (!event.call_id) return next;
      return updateTool(next, event.call_id, (card) => ({ ...card, child: { ...card.child, ...link } }));
    }
    case 'subagent_completed': {
      const prior = state.subagents[event.child_session_id];
      const link: ChildLink = {
        ...(prior ?? { sessionId: event.child_session_id }),
        status: event.success ? 'completed' : 'failed',
        summary: event.summary ?? prior?.summary,
        endedAt: now,
      };
      const next = { ...state, subagents: { ...state.subagents, [link.sessionId]: link } };
      return updateChild(next, link.sessionId, (card) => ({
        ...card,
        child: { ...card.child, ...link },
        completed: true,
        isError: card.isError || !event.success,
      }));
    }
    case 'step_progress':
      return { ...state, usage: addUsage(state.usage, event.token_usage), lastInputTokens: contextTokensOf(event.token_usage), lastContextWindow: event.token_usage.context_window || null };
    case 'compaction_started': {
      const next = {
        ...state,
        compacting: true,
        compactingSince: now,
        summaryProgress: EMPTY_PROGRESS,
      };
      // A model switch says what it is doing in its own line.
      return state.migration ? next : pushNotice(next, { tone: 'info', text: 'Compacting context…' });
    }
    case 'compaction_completed': {
      let next: SessionViewState = {
        ...endCompaction(state),
        lastInputTokens: event.tokens_after,
      };
      if (event.summary?.trim()) {
        next = pushNotice(next, { tone: 'compaction', label: 'Compaction', text: event.summary, markdown: true });
      }
      if (event.compacted_message_count === 0 && !event.summary?.trim()) {
        return pushNotice(next, {
          tone: 'info',
          text: 'No older conversation history to compact yet (recent turns are kept verbatim).',
        });
      }
      return pushNotice(next, { tone: 'info', text: `Context compacted (${event.tokens_before} → ${event.tokens_after} tokens)` });
    }
    case 'session_renamed':
      return { ...state, title: event.title };
    case 'watchdog_message':
      return pushNotice(state, { tone: 'watchdog', label: `Watchdog ${event.kind}`, text: event.content, markdown: true });
    case 'session_idle':
      return { ...state, retry: null };
    case 'session_migration_started':
      return {
        ...state,
        migration: {
          from: event.from,
          from_key: event.from_key,
          to: event.to,
          to_key: event.to_key,
          model: event.model ?? null,
          strategy: event.strategy,
          summary_model: event.summary_model ?? null,
          headline: event.headline,
        },
        migrationSince: now,
        summaryProgress: EMPTY_PROGRESS,
      };
    case 'session_migration_finished':
      return { ...endCompaction(state), migration: null, migrationSince: null, summaryProgress: null };
    case 'session_handoff_started':
      return {
        ...state,
        handoff: { model: event.model, override_current: event.override_current ?? false },
        handoffSince: now,
        summaryProgress: EMPTY_PROGRESS,
      };
    case 'session_handoff_finished':
      return { ...endCompaction(state), handoff: null, handoffSince: null, summaryProgress: null };
    case 'session_summary_progress': {
      const summaryProgress = addOutput(state.summaryProgress, event.delta, event.thinking ?? false, event.words);
      // Unannounced progress in a running session is a compaction whose start
      // this view missed (opened or reloaded midway). Requiring `running` keeps
      // an idle session's handoff out, and guarantees the lock ends with the turn.
      if (state.loaded && state.running && !state.compacting && !state.handoff && !state.migration) {
        return { ...state, compacting: true, compactingSince: now, summaryProgress };
      }
      return { ...state, summaryProgress };
    }
    case 'utility_queued': {
      if (!state.compacting && !state.handoff && !state.migration) return state;
      const summaryProgress = { ...(state.summaryProgress ?? EMPTY_PROGRESS), queued: event.waiting };
      return { ...state, summaryProgress };
    }
    case 'utility_retry': {
      // Only a card shows it. It never locks the chat: a commit message or a
      // bridge summary can retry while no card is open.
      if (!state.compacting && !state.handoff && !state.migration) return state;
      const current = state.summaryProgress ?? EMPTY_PROGRESS;
      const { attempt, max_retries, retry_in_seconds, error } = event;
      return {
        ...state,
        summaryProgress: {
          ...(event.discard_preview ? EMPTY_PROGRESS : current),
          retry: { attempt, max_retries, retry_in_seconds, error },
        },
      };
    }
    case 'waiting_messages_changed':
      return applyWaiting(state, event);
    case 'user_message_added': {
      const existingIdx = state.items.findIndex((item) => item.kind === 'user' && item.key === event.message_id);
      if (existingIdx !== -1) {
        const existing = state.items[existingIdx];
        if (existing?.kind === 'user') {
          const patch: Partial<UserItem> = {};
          if (event.via && !existing.via) patch.via = event.via;
          if (event.origin_session_id && !existing.originSessionId) {
            patch.originSessionId = event.origin_session_id;
            if (event.origin_title) patch.originTitle = event.origin_title;
          }
          const base =
            Object.keys(patch).length > 0
              ? { ...state, items: replaceItem(state.items, existingIdx, { ...existing, ...patch }) }
              : state;
          if (existing.held) return placeDelivered(base, event.message_id);
          return setDelivery(base, event.message_id, undefined);
        }
        return setDelivery(state, event.message_id, undefined);
      }
      // Steered into a running turn, it ends nothing.
      const next = state.running ? state : endTurn(state, now);
      const userItem: UserItem = { kind: 'user', key: event.message_id, text: event.content };
      if (event.via) {
        userItem.via = event.via;
        userItem.createdAt = new Date(now).toISOString();
      }
      if (event.origin_session_id) {
        userItem.originSessionId = event.origin_session_id;
        if (event.origin_title) userItem.originTitle = event.origin_title;
        userItem.createdAt = new Date(now).toISOString();
      }
      return {
        ...next,
        items: [...next.items, userItem],
      };
    }
    case 'message_added': {
      const existingIdx = state.items.findIndex(
        (item) =>
          (item.kind === 'assistant' && (item.messageId === event.message_id || item.key === event.message_id)) ||
          (item.kind === 'notice' && item.key === event.message_id),
      );
      if (existingIdx !== -1) {
        const existing = state.items[existingIdx]!;
        if (existing.kind === 'assistant') {
          const updated: AssistantItem = {
            ...existing,
            content: event.content,
            streaming: false,
          };
          const pendingIndex = state.pendingIndex === existingIdx ? null : state.pendingIndex;
          return {
            ...state,
            pendingIndex,
            items: replaceItem(state.items, existingIdx, updated),
          };
        }
        return {
          ...state,
          items: replaceItem(state.items, existingIdx, { ...existing, text: event.content }),
        };
      }
      const next = finalizePending(state, now);
      const appended: AssistantItem = {
        kind: 'assistant',
        key: event.message_id,
        messageId: event.message_id,
        content: event.content,
        thinking: null,
        thinkingDone: true,
        tools: [],
        streaming: false,
        startedAt: null,
        durationMs: null,
      };
      return {
        ...next,
        items: [...next.items, appended],
      };
    }
    default:
      return state;
  }
}

function setDelivery(state: SessionViewState, key: string, delivery: 'queued' | undefined): SessionViewState {
  const index = state.items.findIndex((item) => item.kind === 'user' && item.key === key);
  if (index === -1) return state;
  const item = state.items[index] as TranscriptItem & { kind: 'user' };
  const { delivery: _removed, ...rest } = item;
  const updated = delivery ? { ...item, delivery } : rest;
  return { ...state, items: replaceItem(state.items, index, updated) };
}

function applyServerMessage(state: SessionViewState, message: ServerMessage, now: number): SessionViewState {
  switch (message.kind) {
    case 'event':
      return applyEvent(state, message as SystemEvent, now);
    case 'message_accepted':
      return setDelivery(state, message.message_id, undefined);
    case 'steer_accepted':
      return setDelivery(state, message.steer_id, undefined);
    case 'steer_rejected':
      // Only a message still waiting: one a re-fetch already queued may be on its way.
      return state.items.some((i) => i.key === message.steer_id && isWaiting(i))
        ? setDelivery(state, message.steer_id, 'queued')
        : state;
    case 'permission_requested':
      if (message.prompt_session_id !== state.sessionId && message.session_id !== state.sessionId) return state;
      if (state.permissions.some((p) => p.request_id === message.request_id)) return state;
      return { ...state, permissions: [...state.permissions, message] };
    default:
      return state;
  }
}

/** A locally started turn: the model has been asked and nothing has streamed yet. */
function awaitingModel(now: number): Pick<SessionViewState, 'phase' | 'lastEventAt'> {
  return { phase: { kind: 'model', since: now }, lastEventAt: now };
}

export function sessionReducer(state: SessionViewState, action: SessionAction): SessionViewState {
  switch (action.type) {
    case 'reset':
      return initialSessionState(action.sessionId);
    case 'hydrate': {
      if (!state.sessionId) return state;
      // After a (re)subscribe the daemon has just re-sent what still waits.
      const previous = action.keepPrompts ? state : dropHeld(state);
      return mergeResync(
        previous,
        hydrateSession(state.sessionId, action.messages, action.session, previous, action.now, action.hasMore ?? false),
        action.messages,
        action.keepPrompts ?? false,
        action.now,
      );
    }
    case 'prepend_history':
      return prependHistory(state, action.messages, action.hasMore, action.now);
    case 'trim_history':
      return trimHistory(state, action.keepLatest);
    case 'event':
      return applyEvent(state, action.event, action.now);
    case 'server':
      return applyServerMessage(state, action.message, action.now);
    case 'local_send': {
      const ended = endTurn(state, action.now);
      return {
        ...ended,
        items: [...ended.items, { kind: 'user', key: action.messageId, text: action.text, delivery: 'sending' }],
        running: true,
        turnStartedAt: action.now,
        question: null,
        ...awaitingModel(action.now),
      };
    }
    case 'local_steer':
      return { ...state, items: [...state.items, { kind: 'user', key: action.steerId, text: action.text, delivery: 'steering' }] };
    case 'dequeue': {
      const index = state.items.findIndex((item) => item.kind === 'user' && item.key === action.key);
      if (index === -1) return state;
      const item = state.items[index] as TranscriptItem & { kind: 'user' };
      const items = state.items.filter((_, i) => i !== index);
      items.push({ ...item, delivery: 'sending' });
      return { ...state, items, running: true, turnStartedAt: action.now, ...awaitingModel(action.now) };
    }
    case 'remove_queued':
      return {
        ...state,
        items: state.items.filter(
          (item) => !(item.kind === 'user' && item.key === action.key && item.delivery === 'queued'),
        ),
      };
    case 'question_answered':
      return { ...state, question: null, running: true, turnStartedAt: action.now, ...awaitingModel(action.now) };
    case 'permission_resolved':
      return { ...state, permissions: state.permissions.filter((p) => p.request_id !== action.requestId) };
    case 'local_notice':
      return pushNotice(state, { tone: action.tone ?? 'info', text: action.text });
    case 'local_clear':
      return {
        ...state,
        items: [],
        pendingIndex: null,
        clearedIds: [
          ...(state.clearedIds ?? []),
          ...state.items.flatMap((item) =>
            item.kind === 'assistant' ? [item.messageId] : item.kind === 'user' && !item.delivery && !item.held ? [item.key] : [],
          ),
        ],
      };
    case 'local_compact':
      return { ...state, running: true, turnStartedAt: state.turnStartedAt ?? action.now, ...awaitingModel(action.now) };
    default:
      return state;
  }
}

/** All queued (rejected-steer) user messages in FIFO order. */
export function queuedMessages(state: SessionViewState): { key: string; text: string }[] {
  return state.items
    .filter((i): i is TranscriptItem & { kind: 'user' } => i.kind === 'user' && i.delivery === 'queued')
    .map((i) => ({ key: i.key, text: i.text }));
}

/** First queued (rejected-steer) message waiting to be sent once idle. */
export function nextQueued(state: SessionViewState): { key: string; text: string } | null {
  if (state.running || state.question) return null;
  const item = state.items.find((i) => i.kind === 'user' && i.delivery === 'queued');
  return item && item.kind === 'user' ? { key: item.key, text: item.text } : null;
}

export { SUBAGENT_TOOLS };
