// Compact labels for the session sidebar.

/** Compact relative time: "now", "5m", "19h", "3d", "5mo", "2y". */
export function compactTime(iso: string | null | undefined, now = Date.now()): string {
  if (!iso) return '';
  const then = Date.parse(iso);
  if (Number.isNaN(then)) return '';
  const seconds = Math.max(0, Math.floor((now - then) / 1000));
  if (seconds < 60) return 'now';
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes}m`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours}h`;
  const days = Math.floor(hours / 24);
  if (days < 60) return `${days}d`;
  const months = Math.floor(days / 30);
  if (months < 12) return `${months}mo`;
  return `${Math.floor(days / 365)}y`;
}

/**
 * Terminal command that resumes `sessionId` in the TUI. `--address` is added
 * when the daemon is not the origin serving this page (the TUI would not
 * otherwise know which daemon to talk to).
 */
export function resumeCommand(sessionId: string, baseUrl: string, pageOrigin: string | null): string {
  const base = `mahcode tui --session ${sessionId}`;
  let serverOrigin: string | null = null;
  try {
    serverOrigin = new URL(baseUrl).origin;
  } catch {
    serverOrigin = null;
  }
  if (serverOrigin && pageOrigin && serverOrigin === pageOrigin) return base;
  return `${base} --address ${baseUrl}`;
}

export function sessionTitle(title: string | null | undefined): string {
  return title?.trim() || 'Untitled session';
}
