// The history entry behind whatever the back button should undo on a phone: the
// open sidebar, or going from a session back to the bot it was opened from.
//
// There is at most one entry however many of these are registered; back goes to
// the newest overlay first, and the entry is added again while any are left.
// Unlike `useBackDismiss`, the page may navigate meanwhile: choosing a session
// rewrites the URL on this entry. So when it is removed the newest hash is put
// back on the one underneath. This lives outside React because switching servers
// unmounts the whole workspace.

const MARK = 'mahcodeDrawer';
/** Longest wait for the history traversal before carrying on without it. */
const TRAVERSE_TIMEOUT_MS = 400;

export interface OverlayEntry {
  /** Return `true` to stay registered: back was used for something else. */
  onBack: () => boolean | void;
}

/** What back undoes, the next one last. */
const stack: OverlayEntry[] = [];
/** Whether our entry is on the history stack. */
let pushed = false;
/** The hash the page is showing. */
let latestHash = '';
/** Set while going back; `hash` is what the URL must end up showing. */
let pending: { hash: string; timer: number } | null = null;
let swallowHashChange = false;

function write(hash: string): void {
  try {
    window.history.replaceState(window.history.state, '', hash);
  } catch {
    /* sandboxed contexts may block history access */
  }
}

/** Rewrite the URL hash. Every route write goes through here so none is lost. */
export function replaceHash(hash: string): void {
  latestHash = hash;
  if (pending) pending.hash = hash;
  write(hash);
}

function writeHash(hash: string): void {
  write(window.location.pathname + window.location.search + hash);
}

/** Add our entry if something needs it. */
function ensureEntry(): void {
  if (pushed || pending || stack.length === 0) return;
  try {
    // A reload keeps the marked entry, which then serves again.
    if (!window.history.state?.[MARK]) window.history.pushState({ ...window.history.state, [MARK]: true }, '');
    pushed = true;
    latestHash = window.location.hash;
  } catch {
    /* without history access the back button keeps its default */
  }
}

function settle(): void {
  if (!pending) return;
  const { hash, timer } = pending;
  pending = null;
  window.clearTimeout(timer);
  if (window.location.hash !== hash) writeHash(hash);
  ensureEntry();
}

function onPopState(): void {
  if (pending) {
    // Our own traversal: the app is already on the right page, so it must not
    // hear about the older hash underneath.
    swallowHashChange = window.location.hash !== pending.hash;
    settle();
  } else if (pushed && !window.history.state?.[MARK]) {
    pushed = false;
    // Back only undoes the top of the stack; the page itself stays.
    if (window.location.hash !== latestHash) {
      swallowHashChange = true;
      writeHash(latestHash);
    }
    const top = stack[stack.length - 1];
    if (top && top.onBack() !== true) remove(top);
    ensureEntry();
  }
}

function remove(entry: OverlayEntry): boolean {
  const at = stack.indexOf(entry);
  if (at >= 0) stack.splice(at, 1);
  return at >= 0;
}

function onHashChange(event: Event): void {
  if (!swallowHashChange) {
    latestHash = window.location.hash;
    return;
  }
  swallowHashChange = false;
  event.stopImmediatePropagation();
}

if (typeof window !== 'undefined') {
  window.addEventListener('popstate', onPopState, true);
  window.addEventListener('hashchange', onHashChange, true);
}

/**
 * Register something back should undo; returns its release. `navigation` goes
 * under every overlay, so those close first whenever they were opened.
 */
export function openOverlayEntry(onBack: OverlayEntry['onBack'], { navigation = false } = {}): () => void {
  const mine: OverlayEntry = { onBack };
  if (navigation) stack.unshift(mine);
  else stack.push(mine);
  ensureEntry();
  return () => {
    if (!remove(mine) || stack.length > 0 || !pushed) return;
    pushed = false;
    pending = { hash: window.location.hash, timer: window.setTimeout(settle, TRAVERSE_TIMEOUT_MS) };
    window.history.back();
  };
}

/** Close the newest open dialog as the Escape key would; false if there is none. */
export function dismissTopDialog(): boolean {
  const dialogs = document.querySelectorAll('[role="dialog"]');
  const top = dialogs[dialogs.length - 1];
  top?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  return top !== undefined;
}
