// Deterministic fake history: mixed heights, code, tool turns, images, and
// turns longer than one page.
import type { MessageRecord } from '../../src/api/types';

export const SESSION_ID = '00000000-0000-4000-8000-000000000001';

const WORDS = 'the daemon keeps one session per chat and streams each step to every client that watches it'.split(' ');

function sentence(seed: number, words: number): string {
  return Array.from({ length: words }, (_, i) => WORDS[(seed * 7 + i * 3) % WORDS.length]).join(' ');
}

function answer(n: number, images: boolean): string {
  const parts = [`§${n} ${sentence(n, 8 + (n % 40))}.`];
  for (let i = 0; i < n % 4; i++) parts.push(`§${n}.${i} ${sentence(n + i, 20 + ((n * 13 + i * 11) % 60))}.`);
  if (n % 5 === 0) {
    const lines = Array.from({ length: 4 + (n % 17) }, (_, i) => `const value${i} = load(${n}, ${i}); // §${n}c${i}`);
    parts.push(['```ts', ...lines, '```'].join('\n'));
  }
  if (n % 7 === 0) parts.push(Array.from({ length: 5 }, (_, i) => `- §${n}l${i} ${sentence(i, 9)}`).join('\n'));
  if (images && n % 9 === 0) parts.push(`![shot ${n}](${location.origin}/img/${n}.svg)`);
  return parts.join('\n\n');
}

/** Lengths of consecutive turns, in messages after the user's. */
const TURN_STEPS = [1, 3, 1, 8, 2, 1, 27, 1, 5, 1, 2, 44, 1, 1, 12];

export function makeHistory(total: number, images = true): MessageRecord[] {
  const messages: MessageRecord[] = [];
  let turn = 0;
  let left = 0;
  for (let n = 0; n < total; n++) {
    const id = `m${String(n).padStart(5, '0')}`;
    const base = { id, session_id: SESSION_ID, thinking: null, token_usage: null, created_at: new Date(1.7e12 + n * 60_000).toISOString() };
    if (left === 0) {
      left = TURN_STEPS[turn++ % TURN_STEPS.length]!;
      messages.push({ ...base, role: 'user', content: `§${n} ${sentence(n, 4 + (n % 30))}?` });
      continue;
    }
    left -= 1;
    const tools = left > 0 || n % 3 === 0 ? 1 + (n % 3) : 0;
    messages.push({
      ...base,
      role: 'assistant',
      content: left === 0 || n % 4 === 0 ? answer(n, images) : '',
      tool_calls: Array.from({ length: tools }, (_, i) => ({
        id: `${id}:c${i}`,
        session_id: SESSION_ID,
        message_id: id,
        tool_name: i % 2 ? 'shell' : 'read',
        arguments: i % 2 ? { command: `cargo test -p crate_${n}` } : { path: `src/file_${n}.rs` },
        result: sentence(n + i, 30),
        is_error: false,
        duration_ms: 400,
        created_at: base.created_at,
      })),
    });
  }
  return messages;
}
