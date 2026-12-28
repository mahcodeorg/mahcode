export interface WorkerFeedback {
  title: string;
  sessionId: string;
  shortId: string;
  workspace?: string;
  outcome: string;
  body: string;
}

const SHORT_ID_LEN = 8;

const WORKER_FINISHED_HEADER_RE =
  /^\[worker "(.+)" \(([^(),\s]+)(?:,\s*workspace:\s*([^)\r\n]+?))?\)\s+finished:\s*([a-z][a-z0-9_-]*)\](?:\r?\n([\s\S]*))?$/i;

const WORKER_NEEDS_INPUT_RE =
  /^\[worker "(.+)" \(([^(),\s]+)(?:,\s*workspace:\s*([^)\r\n]+?))?\)\s+needs input\s+\(([^)\r\n]+)\):\s*([\s\S]*)\]$/i;

function shortenSessionId(id: string): string {
  const trimmed = id.trim();
  return trimmed.length > SHORT_ID_LEN ? trimmed.slice(0, SHORT_ID_LEN) : trimmed;
}

/**
 * Parse a worker wake-up / completion / needs-input message injected by `session_wake.rs`:
 * - `[worker "<title>" (<session-id>[, workspace: <workspace>]) finished: <outcome>]\n<body>`
 * - `[worker "<title>" (<session-id>) needs input (<reason>): <summary>]`
 *
 * Returns `null` for normal user messages or malformed headers.
 */
export function parseWorkerFeedback(content: string): WorkerFeedback | null {
  if (!content.startsWith('[worker "')) return null;

  const finished = WORKER_FINISHED_HEADER_RE.exec(content);
  if (finished) {
    const title = finished[1]?.trim();
    const sessionId = finished[2]?.trim();
    const workspace = finished[3]?.trim() || undefined;
    const outcome = finished[4]?.trim().toLowerCase();
    const body = (finished[5] ?? '').trim();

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

  const needsInput = WORKER_NEEDS_INPUT_RE.exec(content);
  if (!needsInput) return null;

  const title = needsInput[1]?.trim();
  const sessionId = needsInput[2]?.trim();
  const workspace = needsInput[3]?.trim() || undefined;
  const reason = needsInput[4]?.trim().toLowerCase();
  const body = (needsInput[5] ?? '').trim();

  if (!title || !sessionId || !reason) return null;

  return {
    title,
    sessionId,
    shortId: shortenSessionId(sessionId),
    ...(workspace ? { workspace } : {}),
    outcome: `needs input (${reason})`,
    body,
  };
}
