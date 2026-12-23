// The two steps of a bot compaction with Bot Context on: writing the summary,
// and updating the context page. Either can finish first, and events can be
// missed, so `GET .../context` (`updating`) settles anything left running.

import type { BotContextStage } from '../api/botContext';
import type { SystemEvent } from '../api/types';

export type StepStatus = 'running' | 'done' | 'failed';

export interface ContextStep {
  status: StepStatus;
  /** Null until the first progress event. */
  stage: BotContextStage | null;
  chunk: number;
  chunks: number;
}

export interface CompactionSteps {
  summary: StepStatus;
  /** Null until a context job for this compaction is seen. */
  context: ContextStep | null;
  /** An hourly or manual job is running: its progress is not this compaction's. */
  otherJob: boolean;
}

export type BotContextEvent = Extract<SystemEvent, { type: `bot_context_${string}` }>;

const RUNNING: ContextStep = { status: 'running', stage: null, chunk: 0, chunks: 0 };

export function isBotContextEvent(event: SystemEvent): event is BotContextEvent {
  return event.type.startsWith('bot_context_');
}

/** A compaction began. A context job already announced for it is kept. */
export function startSteps(steps: CompactionSteps | null): CompactionSteps {
  return {
    summary: 'running',
    context: steps?.context?.status === 'running' ? steps.context : null,
    otherJob: steps?.otherJob ?? false,
  };
}

/** The summary step ended. `unknown` (stopped without a result) drops the card. */
export function endSummary(
  steps: CompactionSteps | null,
  outcome: 'done' | 'failed' | 'unknown',
): CompactionSteps | null {
  if (!steps || outcome === 'unknown') return null;
  return { ...steps, summary: outcome };
}

export function applyContextEvent(
  steps: CompactionSteps | null,
  compacting: boolean,
  event: BotContextEvent,
): CompactionSteps | null {
  // A compaction whose context job we have not seen yet may adopt one mid-way.
  const adoptable = compacting && !steps?.context && !steps?.otherJob;
  const current: CompactionSteps = steps ?? { summary: compacting ? 'running' : 'done', context: null, otherJob: false };
  switch (event.type) {
    case 'bot_context_update_started':
      if (event.trigger === 'compaction') return { ...current, context: RUNNING, otherJob: false };
      return steps || compacting ? { ...current, otherJob: true } : steps;
    case 'bot_context_progress':
      if (current.context?.status !== 'running' && !adoptable) return steps;
      return {
        ...current,
        context: { status: 'running', stage: event.stage, chunk: event.chunk, chunks: event.chunks },
      };
    case 'bot_context_update_finished':
      if (current.context?.status !== 'running' && !adoptable) {
        return steps?.otherJob ? { ...steps, otherJob: false } : steps;
      }
      return { ...current, context: { ...(current.context ?? RUNNING), status: event.ok ? 'done' : 'failed' } };
    default:
      return steps;
  }
}

/** Settle the context step against what the daemon reports right now. */
export function reconcileSteps(
  steps: CompactionSteps | null,
  compacting: boolean,
  status: { updating: boolean; last_error: string | null },
): CompactionSteps | null {
  if (status.updating) {
    if (!compacting || steps?.context || steps?.otherJob) return steps;
    return { summary: 'running', otherJob: false, ...steps, context: RUNNING };
  }
  if (steps?.context?.status !== 'running') return steps;
  return { ...steps, context: { ...steps.context, status: status.last_error ? 'failed' : 'done' } };
}

/** Whether the card stays up after the compaction itself has ended. */
export function stepsLinger(steps: CompactionSteps | null): boolean {
  if (!steps?.context) return false;
  return steps.context.status !== 'done' || steps.summary === 'failed';
}
