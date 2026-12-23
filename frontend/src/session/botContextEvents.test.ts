import { describe, expect, it } from 'vitest';
import type { BotContextTrigger } from '../api/botContext';
import type { SystemEvent } from '../api/types';
import { sessionReducer } from './reducer';
import { initialSessionState, type SessionViewState } from './state';

const ids = { session_id: 's1', bot_id: 'b1' };
const events = (trigger: BotContextTrigger): SystemEvent[] => [
  { type: 'bot_context_update_started', trigger, ...ids },
  { type: 'bot_context_progress', trigger, stage: 'extracting', chunk: 1, chunks: 2, ...ids },
  { type: 'bot_context_update_finished', trigger, ok: false, added: 0, updated: 0, archived: 0, version: 1, error: 'boom', ...ids },
];
const loaded = (running: boolean): SessionViewState => ({ ...initialSessionState('s1'), loaded: true, running });
const run = (list: SystemEvent[], state: SessionViewState) =>
  list.reduce((s, event) => sessionReducer(s, { type: 'event', event, now: 1000 }), state);

describe('background Bot Context updates', () => {
  it.each(['idle', 'hourly', 'manual'] as const)('a %s update leaves the chat alone', (trigger) => {
    const compacting = run([{ type: 'compaction_started', session_id: 's1' }], loaded(true));
    for (const before of [loaded(false), loaded(true), compacting]) {
      expect(run(events(trigger), before)).toBe(before);
    }
  });
});
