const STEP_MS = 100;

/**
 * Put the cursor in the message box of a chat that is just opening. The box can
 * be replaced while the chat loads, so keep watching for a short while and
 * focus the new one; stop as soon as the person moves somewhere else.
 */
export function focusComposer(ticks = 30, focused = false): void {
  const box = document.querySelector<HTMLTextAreaElement>('textarea[aria-label="Message"]');
  const active = document.activeElement;
  const lost = !active || active === document.body;
  if (focused && !lost && active !== box) return;
  if (box && active !== box) box.focus();
  const done = focused || (box !== null && document.activeElement === box);
  if (ticks > 0) setTimeout(() => focusComposer(ticks - 1, done), STEP_MS);
}
