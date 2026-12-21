// Context size of a usage record: the prompt size of the latest model call.
//
// The daemon stamps `context_tokens` on new records (for external engines the
// summed counters cover a whole turn, so only the stamp is right). Records
// without it come from native single-call steps, whose `input_tokens` already
// includes the cached prefix.

import type { TokenUsage } from '../api/types';

export function contextTokensOf(usage: TokenUsage): number {
  const stamped = usage.context_tokens;
  return typeof stamped === 'number' && stamped > 0 ? stamped : usage.input_tokens;
}
