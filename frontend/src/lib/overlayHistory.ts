// The history entry behind the phone sidebar, so the back button closes it.
//
// Unlike `useBackDismiss`, the page may navigate while the sidebar closes:
// choosing a session rewrites the URL on the sidebar's own entry. So the entry
// is removed and the newest hash is then put back on the one underneath. This
// lives outside React because switching servers unmounts the whole workspace.

const MARK = 'mahcodeDrawer';
/** Longest wait for the history traversal before carrying on without it. */
const TRAVERSE_TIMEOUT_MS = 400;

export interface OverlayEntry {
  onBack: () => void;
}

/** The entry on the history stack. */
let entry: OverlayEntry | null = null;
/** Opened again while the previous entry was still being removed. */
let queued: OverlayEntry | null = null;
/** Set while going back; `hash` is what the URL must end up showing. */
let pending: { hash: string; timer: number } | null = null;
let swallowHashChange = false;

function write(hash: string): void {
  try {
    window.history.replaceState(null, '', hash);
  } catch {
    /* sandboxed contexts may block history access */
  }
}

/** Rewrite the URL hash. Every route write goes through here so none is lost. */
export function replaceHash(hash: string): void {
  if (pending) pending.hash = hash;
  write(hash);
}

function push(next: OverlayEntry): void {
  try {
    window.history.pushState({ ...window.history.state, [MARK]: true }, '');
    entry = next;
  } catch {
    /* without history access the back button keeps its default */
  }
}

function settle(): void {
  if (!pending) return;
  const { hash, timer } = pending;
  pending = null;
  window.clearTimeout(timer);
  if (window.location.hash !== hash) write(window.location.pathname + window.location.search + hash);
  const next = queued;
  queued = null;
  if (next) push(next);
}

function onPopState(): void {
  if (pending) {
    // Our own traversal: the app is already on the right page, so it must not
    // hear about the older hash underneath.
    swallowHashChange = window.location.hash !== pending.hash;
    settle();
  } else if (entry && !window.history.state?.[MARK]) {
    const { onBack } = entry;
    entry = null;
    onBack();
  }
}

function onHashChange(event: Event): void {
  if (!swallowHashChange) return;
  swallowHashChange = false;
  event.stopImmediatePropagation();
}

if (typeof window !== 'undefined') {
  window.addEventListener('popstate', onPopState, true);
  window.addEventListener('hashchange', onHashChange, true);
}

/** Add the entry; `onBack` runs if the user goes back. Returns its release. */
export function openOverlayEntry(onBack: () => void): () => void {
  const mine: OverlayEntry = { onBack };
  if (pending) queued = mine;
  else push(mine);
  return () => {
    if (queued === mine) queued = null;
    if (entry !== mine) return;
    entry = null;
    pending = { hash: window.location.hash, timer: window.setTimeout(settle, TRAVERSE_TIMEOUT_MS) };
    window.history.back();
  };
}
