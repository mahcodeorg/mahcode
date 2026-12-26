import { watchViewport, type ViewportBox } from './visualViewport';

const TEXT_FIELD = 'textarea, input:not([type=checkbox], [type=radio], [type=range], [type=file], [type=button]), [contenteditable="true"]';

/**
 * iOS lays the keyboard over the page: `dvh` and the layout viewport do not
 * change, and the scroll guard undoes the page scroll that would reveal the
 * field. While a keyboard is up this publishes the visible area as
 * `--vv-top` / `--vv-height` and sets `data-keyboard` on the root, and
 * `index.css` fits the app shell and dialogs into it. CSS variables rather
 * than React state, so viewport events re-render nothing.
 */
export function installKeyboardViewport(root: HTMLElement = document.documentElement): () => void {
  let height = '';
  let frame = 0;
  const clear = () => {
    height = '';
    root.removeAttribute('data-keyboard');
    root.style.removeProperty('--vv-top');
    root.style.removeProperty('--vv-height');
  };
  const apply = (box: ViewportBox) => {
    // Desktop windows only resize; they have no on-screen keyboard.
    if (!box.keyboardOpen || !window.matchMedia('(pointer: coarse)').matches) {
      if (height) clear();
      return;
    }
    // Zoomed in, the reader pans around: keep the size, do not chase the pan.
    const zoomed = box.scale > 1.01;
    const nextHeight = `${Math.round(box.height * box.scale)}px`;
    root.setAttribute('data-keyboard', '');
    root.style.setProperty('--vv-top', `${zoomed ? 0 : Math.round(box.top)}px`);
    if (nextHeight === height) return;
    height = nextHeight;
    root.style.setProperty('--vv-height', nextHeight);
    // A field inside a scroller (question card, dialog form) may now be cut off.
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => {
      const field = document.activeElement;
      if (field?.matches(TEXT_FIELD)) field.scrollIntoView?.({ block: 'nearest' });
    });
  };
  const stop = watchViewport(apply);
  return () => {
    stop();
    cancelAnimationFrame(frame);
    clear();
  };
}
