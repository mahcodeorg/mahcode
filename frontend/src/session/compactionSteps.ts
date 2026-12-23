// The two steps of a bot compaction with Bot Context on: writing the summary,
// and updating the context page. `compaction_completed` follows both. Events can
// be missed, so `GET .../context` (`updating`) settles a step left running.

import type { BotContextStage } from '../api/botContext';
import type { ModelRetry, SystemEvent } from '../api/types';

export type StepStatus = 'running' | 'done' | 'failed' | 'skipped';

export interface ContextStep {
  status: StepStatus;
  /** Null until the first progress event. */
  stage: BotContextStage | null;
  chunk: number;
  chunks: number;
  /** Set while the stage's model request waits to be repeated. */
  retry?: ModelRetry;
  /** Set while the stage's model request waits for a free slot. */
  queued?: boolean;
}

export interface CompactionSteps {
  summary: 'running' | 'done' | 'skipped';
  /** Null until this compaction's context job is announced. */
  context: ContextStep | null;
}

export type ContextJobEvent = Extract<
  SystemEvent,
  { type: 'bot_context_update_started' | 'bot_context_progress' | 'bot_context_update_finished' }
>;

const RUNNING: ContextStep = { status: 'running', stage: null, chunk: 0, chunks: 0 };

export function isContextJobEvent(event: SystemEvent): event is ContextJobEvent {
  return (
    event.type === 'bot_context_update_started' ||
    event.type === 'bot_context_progress' ||
    event.type === 'bot_context_update_finished'
  );
}

export function startSteps(): CompactionSteps {
  return { summary: 'running', context: null };
}

export function startSkippedSummarySteps(): CompactionSteps {
  return { summary: 'skipped', context: RUNNING };
}

export function markSummaryReady(steps: CompactionSteps | null): CompactionSteps {
  return { context: null, ...steps, summary: 'done' };
}

/** Only for events whose `trigger` is `compaction`. */
export function applyContextJob(steps: CompactionSteps | null, event: ContextJobEvent): CompactionSteps {
  const current =
    steps ??
    (event.trigger === 'compaction' &&
    !event.holds_chat &&
    (event.type === 'bot_context_update_started' || event.type === 'bot_context_progress')
      ? startSkippedSummarySteps()
      : startSteps());
  switch (event.type) {
    case 'bot_context_update_started':
      return { ...current, context: RUNNING };
    case 'bot_context_progress':
      return {
        ...current,
        context: {
          status: 'running',
          stage: event.stage,
          chunk: event.chunk,
          chunks: event.chunks,
          retry: event.retry,
          queued: event.queued,
        },
      };
    case 'bot_context_update_finished':
      return { ...current, context: { ...(current.context ?? RUNNING), status: event.ok ? 'done' : 'failed' } };
  }
}

/**
 * The compaction completed. Only a failure is still worth showing; a step still
 * `running` here missed its end and is kept, unseen, for the status check.
 */
export function completeSteps(steps: CompactionSteps | null): CompactionSteps | null {
  if (!steps?.context || steps.context.status === 'done') return null;
  return { ...steps, summary: 'done' };
}

/** Settle a running context step against what the daemon reports right now. */
export function reconcileSteps(
  steps: CompactionSteps | null,
  compacting: boolean,
  status: { updating: boolean; last_error: string | null },
): CompactionSteps | null {
  if (steps?.context?.status !== 'running') return steps;
  // Once the compaction is over, a running job is a later one.
  if (status.updating) return compacting ? steps : null;
  return { ...steps, context: { ...steps.context, status: status.last_error ? 'failed' : 'done' } };
}

/** Whether the card stays up after the compaction has ended. */
export function stepsLinger(steps: CompactionSteps | null): boolean {
  return steps?.context?.status === 'failed' || (steps?.summary === 'skipped' && steps.context !== null);
}
