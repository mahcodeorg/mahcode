export interface ScheduledPing {
  name: string;
  body: string;
}

const SCHEDULED_PING_PREFIX = '[Scheduled ping';

const SCHEDULED_PING_QUOTED_RE =
  /^\[Scheduled ping\s+[—–-]\s+"(.+)"\](?:\r?\n([\s\S]*))?$/;

const SCHEDULED_PING_UNQUOTED_RE =
  /^\[Scheduled ping\s+[—–-]\s+([^\]\r\n]+)\](?:\r?\n([\s\S]*))?$/;

/**
 * Parse a scheduled bot ping message injected by `automation_runner.rs`:
 * `[Scheduled ping — "<name>"]\n<prompt>`
 *
 * Also accepts en-dash (`–`), ASCII hyphen (`-`), and unquoted names.
 * Returns `null` for normal user messages or malformed headers.
 */
export function parseScheduledPing(content: string): ScheduledPing | null {
  if (!content.startsWith(SCHEDULED_PING_PREFIX)) return null;

  const quotedMatch = SCHEDULED_PING_QUOTED_RE.exec(content);
  if (quotedMatch) {
    const name = quotedMatch[1]?.trim();
    if (!name) return null;
    const body = (quotedMatch[2] ?? '').trim();
    return { name, body };
  }

  const unquotedMatch = SCHEDULED_PING_UNQUOTED_RE.exec(content);
  if (!unquotedMatch) return null;

  const rawName = unquotedMatch[1]?.trim() ?? '';
  // Reject empty quoted names like `[Scheduled ping — ""]`.
  if (!rawName || rawName === '""') return null;

  const body = (unquotedMatch[2] ?? '').trim();
  return { name: rawName, body };
}
