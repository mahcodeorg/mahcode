export interface WorkerFeedback {
  title: string;
  sessionId: string;
  shortId: string;
  workspace?: string;
  outcome: string;
  body: string;
}

const SHORT_ID_LEN = 8;

const WORKER_FEEDBACK_HEADER_RE =
  /^\[worker "(.+)" \(([^(),\s]+)(?:,\s*workspace:\s*([^)\r\n]+?))?\)\s+finished:\s*([a-z][a-z0-9_-]*)\](?:\r?\n([\s\S]*))?$/i;

function shortenSessionId(id: string): string {
  const trimmed = id.trim();
  return trimmed.length > SHORT_ID_LEN ? trimmed.slice(0, SHORT_ID_LEN) : trimmed;
}

/**
 * Parse a worker wake-up / completion message injected by `session_wake.rs`:
 * `[worker "<title>" (<session-id>[, workspace: <workspace>]) finished: <outcome>]\n<body>`
 *
 * Returns `null` for normal user messages or malformed headers.
 */
export function parseWorkerFeedback(content: string): WorkerFeedback | null {
  if (!content.startsWith('[worker "')) return null;
  const match = WORKER_FEEDBACK_HEADER_RE.exec(content);
  if (!match) return null;

  const title = match[1]?.trim();
  const sessionId = match[2]?.trim();
  const workspace = match[3]?.trim() || undefined;
  const outcome = match[4]?.trim().toLowerCase();
  const body = (match[5] ?? '').trim();

  if (!title || !sessionId || !outcome) return null;

  return {
    title,
    sessionId,
    shortId: shortenSessionId(sessionId),
    ...(workspace ? { workspace } : {}),
    outcome,
    body,
  };
}
