// Pure projection from flat transcript items to logical turns.
//
// Mapped reducer/hydration signals (from `session/reducer.ts` and `session/hydrate.ts`):
// - `running`: `options.running` (set by `local_send`, `dequeue`, `question_answered`,
//   `local_compact`, `session_status_changed('running')`, `provider_retry`, and
//   `hydrateSession` when `session.status === 'running'`), any `AssistantItem.streaming`,
//   or any `ToolCard` with `completed === false`.
// - `failed`: any `NoticeItem` with `tone === 'error'` (emitted by `error_occurred` or
//   `local_notice`), or a turn with no `finalAssistantItem` whose last `ToolCard` has
//   `isError === true` and that no later user message cut short. A message that is
//   queued or still waiting to be picked up cuts nothing short.
// - `interrupted`: any `ToolCard` with `interrupted === true` (set by `finalizeAssistant`
//   on turn end/abort or `hydrateSession` when `result == null && !is_error`) when the turn
//   did not end with a subsequent non-interrupted `finalAssistantItem`. Calls ended by a
//   steer (`ToolCard.steered`, see `steering.ts`) do not count: the work went on in the
//   next turn.
// - `completed`: any other finished turn.
//
// Error notices are not persisted. After a reload, a faulted turn that the user has
// since replied to is stored exactly like one they steered after a failed tool, so
// both read as `completed`; the failed tool card itself stays red.

import { isWaiting, type AssistantItem, type ToolCard, type TranscriptItem, type UserItem } from './state';

export type TurnStatus = 'running' | 'completed' | 'interrupted' | 'failed';

export interface Turn {
  id: string;
  userItem: UserItem | null;
  /** Everything between `userItem` and `finalAssistantItem` (folded when finished). */
  items: TranscriptItem[];
  /** Last assistant text in the turn, shown unfolded. */
  finalAssistantItem: AssistantItem | null;
  /** Trailing notices after `finalAssistantItem`, kept visible below it. */
  trailingItems: TranscriptItem[];
  status: TurnStatus;
  startedAt: number | null;
  endedAt: number | null;
  durationMs: number | null;
}

export interface ProjectTurnsOptions {
  running?: boolean;
  turnStartedAt?: number | null;
  now?: number;
}

/**
 * Stable key for tracking a turn's UI expanded/collapsed state across history prepends.
 * Prefers the tail key (`finalAssistantItem` or last folded item) because a headless
 * leading turn's `id` shifts whenever older steps or its `userItem` are prepended.
 */
export function turnExpandKey(turn: Turn): string {
  return turn.finalAssistantItem?.key ?? turn.items[turn.items.length - 1]?.key ?? turn.id;
}

/** Format a duration in milliseconds as `4s`, `1m 12s`, or `1h 3m 5s`. */
export function formatDuration(ms: number): string {
  const total = Math.max(0, Math.floor(Number.isFinite(ms) ? ms / 1000 : 0));
  if (total < 60) return `${total}s`;
  const m = Math.floor(total / 60);
  const s = total % 60;
  if (m < 60) return `${m}m ${s}s`;
  const h = Math.floor(m / 60);
  return `${h}h ${m % 60}m ${s}s`;
}

interface RawTurn {
  userItem: UserItem | null;
  rawItems: TranscriptItem[];
}

function groupRawTurns(items: TranscriptItem[]): RawTurn[] {
  const groups: RawTurn[] = [];
  let current: RawTurn | null = null;

  for (const item of items) {
    if (item.kind === 'user') {
      if (current) groups.push(current);
      current = { userItem: item, rawItems: [] };
    } else {
      if (!current) current = { userItem: null, rawItems: [] };
      current.rawItems.push(item);
    }
  }
  if (current) groups.push(current);
  return groups;
}

/** Queued for later, or still waiting for the running turn to pick it up. */
function isUnsent(item: UserItem): boolean {
  return item.delivery === 'queued' || isWaiting(item);
}

function collectTools(items: TranscriptItem[]): ToolCard[] {
  const tools: ToolCard[] = [];
  for (const item of items) {
    if (item.kind === 'assistant') {
      tools.push(...item.tools);
    }
  }
  return tools;
}

function extractFinalAssistant(rawItems: TranscriptItem[]): {
  items: TranscriptItem[];
  finalAssistantItem: AssistantItem | null;
  trailingItems: TranscriptItem[];
} {
  let endIdx = rawItems.length - 1;
  while (endIdx >= 0 && rawItems[endIdx]?.kind === 'notice') {
    endIdx -= 1;
  }
  const last = endIdx >= 0 ? rawItems[endIdx] : undefined;
  if (last?.kind === 'assistant' && last.content.trim().length > 0) {
    const trailingItems = rawItems.slice(endIdx + 1);
    if (last.tools.length === 0 && !last.thinking) {
      return {
        items: rawItems.slice(0, endIdx),
        finalAssistantItem: last,
        trailingItems,
      };
    }
    return {
      items: [...rawItems.slice(0, endIdx), { ...last, content: '' }],
      finalAssistantItem: { ...last, thinking: null, tools: [] },
      trailingItems,
    };
  }
  return { items: rawItems, finalAssistantItem: null, trailingItems: [] };
}

function firstStartTimestamp(
  rawItems: TranscriptItem[],
  tools: ToolCard[],
): number | null {
  for (const item of rawItems) {
    if (item.kind === 'assistant' && item.startedAt !== null) {
      return item.startedAt;
    }
  }
  for (const tool of tools) {
    if (tool.startedAt !== undefined) return tool.startedAt;
    if (tool.child?.startedAt !== undefined) return tool.child.startedAt;
  }
  return null;
}

function lastEndTimestamp(rawItems: TranscriptItem[]): number | null {
  for (let i = rawItems.length - 1; i >= 0; i -= 1) {
    const item = rawItems[i];
    if (item?.kind === 'assistant' && item.startedAt !== null && item.durationMs !== null) {
      return item.startedAt + item.durationMs;
    }
  }
  return null;
}

function sumAssistantDurations(rawItems: TranscriptItem[]): number | null {
  let total = 0;
  let hasDuration = false;
  for (const item of rawItems) {
    if (item.kind === 'assistant' && item.durationMs !== null) {
      total += item.durationMs;
      hasDuration = true;
    }
  }
  return hasDuration ? total : null;
}

export function projectTurns(
  transcriptItems: TranscriptItem[],
  options: ProjectTurnsOptions = {},
): Turn[] {
  const now = options.now ?? Date.now();
  const groups = groupRawTurns(transcriptItems);
  const lastSentIdx = groups.reduce(
    (last, group, idx) => (group.userItem && !isUnsent(group.userItem) ? idx : last),
    -1,
  );
  // The turn the session's run belongs to: not one that only waits its turn.
  const runningIdx = groups.reduce(
    (last, group, idx) => (group.userItem && isUnsent(group.userItem) && group.rawItems.length === 0 ? last : idx),
    -1,
  );

  return groups.map((group, idx) => {
    const isQueuedOnly = Boolean(group.userItem && isUnsent(group.userItem)) && group.rawItems.length === 0;
    const tools = collectTools(group.rawItems);

    const hasStreamingAssistant = group.rawItems.some(
      (item) => item.kind === 'assistant' && item.streaming,
    );
    const hasIncompleteTool = tools.some((tool) => !tool.completed);
    const isRunning =
      !isQueuedOnly &&
      (hasStreamingAssistant || hasIncompleteTool || (idx === runningIdx && Boolean(options.running)));

    const { items, finalAssistantItem, trailingItems } = extractFinalAssistant(group.rawItems);

    const hasErrorNotice = group.rawItems.some(
      (item) => item.kind === 'notice' && item.tone === 'error',
    );
    const lastTool = tools[tools.length - 1];
    const cutShort = idx < lastSentIdx;
    const endedOnFailedTool = !cutShort && !finalAssistantItem && Boolean(lastTool?.isError);
    const wasInterrupted = (tool: ToolCard) => tool.interrupted === true && !tool.steered;
    const hasInterruptedTool = tools.some(wasInterrupted);
    const lastItem = group.rawItems[group.rawItems.length - 1];
    const lastItemInterrupted =
      lastItem?.kind === 'assistant' && lastItem.tools.some(wasInterrupted);

    let status: TurnStatus;
    if (isRunning) {
      status = 'running';
    } else if (hasErrorNotice || endedOnFailedTool) {
      status = 'failed';
    } else if (hasInterruptedTool && (!finalAssistantItem || lastItemInterrupted)) {
      status = 'interrupted';
    } else {
      status = 'completed';
    }

    const firstStart = firstStartTimestamp(group.rawItems, tools);
    const startedAt = isRunning
      ? (options.turnStartedAt ?? firstStart)
      : firstStart;
    const endedAt = isRunning ? null : lastEndTimestamp(group.rawItems);

    let durationMs: number | null;
    if (isRunning) {
      durationMs = startedAt !== null ? Math.max(0, now - startedAt) : null;
    } else if (startedAt !== null && endedAt !== null) {
      durationMs = Math.max(0, endedAt - startedAt);
    } else {
      durationMs = sumAssistantDurations(group.rawItems);
    }

    const id = group.userItem
      ? group.userItem.key
      : (group.rawItems[0]?.key ?? `turn-${idx}`);

    return {
      id,
      userItem: group.userItem,
      items,
      finalAssistantItem,
      trailingItems,
      status,
      startedAt,
      endedAt,
      durationMs,
    };
  });
}
