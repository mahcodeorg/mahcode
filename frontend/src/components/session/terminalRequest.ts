// The tab strip's "+ → Terminal" asks the session pane that owns the project
// terminal to open it. Session panes subscribe with their own session id.

const EVENT = 'open-project-terminal';
const bus = new EventTarget();

export function requestProjectTerminal(sessionId: string): void {
  bus.dispatchEvent(new CustomEvent<string>(EVENT, { detail: sessionId }));
}

/** Calls `open` whenever a terminal is requested for `sessionId`; returns the unsubscribe. */
export function onProjectTerminalRequest(sessionId: string, open: () => void): () => void {
  const listener = (event: Event) => {
    if ((event as CustomEvent<string>).detail === sessionId) open();
  };
  bus.addEventListener(EVENT, listener);
  return () => bus.removeEventListener(EVENT, listener);
}
