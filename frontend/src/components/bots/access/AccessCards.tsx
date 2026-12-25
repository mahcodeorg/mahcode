// The cards of a bot that are still open in its chat: the waiting requests,
// and answers the bot has not been told yet.

import type { BotAccessState } from '../../../hooks/useBotAccess';
import { AccessCard, type AccessBot } from './AccessCard';

/** What to show below the chat. `shown` holds the ids of messages in it. */
export function openRequests(state: BotAccessState, shown?: ReadonlySet<string>) {
  const requests = state.access?.requests ?? [];
  const recent = Date.now() / 1000 - 60;
  return requests
    .filter(
      (request) =>
        request.status === 'pending' ||
        (request.notice_id !== null && (request.decided_at ?? 0) > recent && !shown?.has(request.notice_id)),
    )
    .slice()
    .reverse();
}

export function AccessCards({
  bot,
  state,
  shown,
  className = 'space-y-3',
}: {
  bot: AccessBot;
  state: BotAccessState;
  shown?: ReadonlySet<string>;
  className?: string;
}) {
  const requests = openRequests(state, shown);
  return (
    <div className={requests.length > 0 ? className : 'sr-only'} aria-live="polite">
      {requests.map((request) => (
        <AccessCard
          key={request.id}
          bot={bot}
          request={request}
          busy={state.busy}
          error={state.error}
          onAnswer={(answer) => void state.act((api) => api.answer(request.id, answer))}
        />
      ))}
    </div>
  );
}
