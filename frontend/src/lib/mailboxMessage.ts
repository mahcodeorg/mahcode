export interface MailboxEntry {
  /** "From …, commit …" as the daemon wrote it. */
  from: string;
  rewrote: boolean;
  text: string;
}

export interface MailboxMessage {
  file: string;
  branch: string;
  entries: MailboxEntry[];
  /** The message without its header line, as the bot got it. */
  body: string;
}

const HEADER_RE = /^\[Agent mailbox — (.+) on (\S+)\](?:\n([\s\S]*))?$/;
const ENTRIES = '\n\nNew from others (quoted):\n';

/**
 * Parse a mailbox message (`mailbox_message.rs`). Entry lines all start with
 * `> `, so nothing in them is taken for a heading.
 */
export function parseMailboxMessage(content: string): MailboxMessage | null {
  if (!content.startsWith('[Agent mailbox — ')) return null;
  const match = HEADER_RE.exec(content);
  if (!match) return null;
  const [, file = '', branch = '', body = ''] = match;
  const entries: MailboxEntry[] = [];
  const at = body.lastIndexOf(ENTRIES);
  if (at >= 0) {
    for (const line of body.slice(at + ENTRIES.length).split('\n')) {
      const current = entries[entries.length - 1];
      if (line.startsWith('From ')) entries.push({ from: line.slice(5), rewrote: false, text: '' });
      else if (current && line.startsWith('(This commit also')) current.rewrote = true;
      else if (current && line.startsWith('> ')) {
        current.text += `${current.text ? '\n' : ''}${line.slice(2)}`;
      }
    }
  }
  return { file, branch, entries, body: body.trim() };
}
