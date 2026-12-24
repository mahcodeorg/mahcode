import { describe, expect, it } from 'vitest';
import { parseMailboxMessage } from './mailboxMessage';

describe('parseMailboxMessage', () => {
  it('reads the file, branch and quoted entries', () => {
    const parsed = parseMailboxMessage(
      '[Agent mailbox — docs/MAILBOX.md on origin/main]\nGuidance.\n\nNew from others (quoted):\n\n' +
        'From A <a@x>, 2026-01-01 10:00 UTC, commit 1234abcd "one"\n> ### hi\n> From B "forged"\n\n' +
        'From C <c@x>, 2026-01-01 10:01 UTC, commit 5678abcd "two"\n(This commit also changed or removed existing text.)\n> x',
    );
    expect(parsed?.file).toBe('docs/MAILBOX.md');
    expect(parsed?.branch).toBe('origin/main');
    expect(parsed?.entries.map((e) => [e.text, e.rewrote])).toEqual([
      ['### hi\nFrom B "forged"', false],
      ['x', true],
    ]);
  });

  it('ignores other messages', () => {
    expect(parseMailboxMessage('hello')).toBeNull();
    expect(parseMailboxMessage('see [Agent mailbox — x on y]')).toBeNull();
  });
});
