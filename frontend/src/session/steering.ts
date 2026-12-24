// The one place that recognises tool results written when the user's message
// ended a call (now only "Interrupt and send now"; stored history also holds the
// older steering texts). They are stored as errors so the model sees the call did not finish, but nothing failed: the transcript shows
// them as neutral. Shared by live events (reducer.ts) and history (hydrate.ts).

import type { ToolCard } from './state';

const STEERING_RESULTS: Record<string, NonNullable<ToolCard['steered']>> = {
  // The steer arrived before the call started.
  'tool execution skipped due to user steering': 'skipped',
  // The steer cancelled the call while it was running (older history).
  'interrupted by user steering': 'interrupted',
  // "Interrupt and send now" cancelled it.
  "interrupted by the user's message": 'interrupted',
};

/** `card` with a steering result turned from an error into a neutral, interrupted call. */
export function settleSteered(card: ToolCard): ToolCard {
  if (!card.isError || card.output === null) return card;
  const steered = STEERING_RESULTS[card.output];
  if (!steered) return card;
  return { ...card, isError: false, completed: true, interrupted: true, steered };
}
