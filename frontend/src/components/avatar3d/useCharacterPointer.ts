/**
 * Pointer input for the character. Its box takes no pointer events, so wheel and
 * touch scrolling over it stay the browser's own; presses, hover and double
 * clicks are picked up on the chat column where the character is really drawn.
 */
import { useEffect, useRef, type RefObject } from 'react';

/** Movement before a press becomes a drag (or, on touch, stays a scroll). */
const DRAG_AFTER = 4;
/** A finger must rest this long to pick the character up; a swipe scrolls. */
export const TOUCH_HOLD_MS = 350;

export interface CharacterPointer {
  onHover: (over: boolean) => void;
  onTap: (pointerType: string) => void;
  /** Total movement since the press began. */
  onDrag: (dx: number, dy: number) => void;
  onDragStart: () => void;
  /** `moved` is false when the drag was cancelled. */
  onDrop: (dx: number, dy: number) => void;
  onDoubleClick: () => void;
}

/** True when `event` is on the drawn part, respecting whatever is stacked above. */
function isOn(hit: HTMLElement, event: MouseEvent): boolean {
  if (event.target === hit) return true;
  const box = hit.getBoundingClientRect();
  const { clientX: x, clientY: y } = event;
  if (x < box.left || x > box.right || y < box.top || y > box.bottom) return false;
  hit.style.pointerEvents = 'auto';
  const top = document.elementFromPoint?.(x, y);
  hit.style.pointerEvents = '';
  return top === hit;
}

export function useCharacterPointer(hitRef: RefObject<HTMLElement | null>, handlers: CharacterPointer): void {
  const latest = useRef(handlers);
  latest.current = handlers;

  useEffect(() => {
    const hit = hitRef.current;
    const column = hit?.closest('[data-testid=character-3d-layer]')?.parentElement;
    if (!hit || !column) return;
    let press: { id: number; x: number; y: number; type: string; dragging: boolean } | null = null;
    let hold: ReturnType<typeof setTimeout> | undefined;
    let held = false;
    let over = false;
    let swallowClick = false;

    const hover = (next: boolean) => {
      if (next === over) return;
      over = next;
      column.toggleAttribute('data-over-character', next);
      latest.current.onHover(next);
    };
    const end = () => {
      clearTimeout(hold);
      press = null;
      held = false;
      column.style.userSelect = '';
      column.style.removeProperty('-webkit-user-select');
      column.removeAttribute('data-dragging-character');
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
      window.removeEventListener('pointercancel', cancel);
    };
    const move = (event: PointerEvent) => {
      if (!press || press.id !== event.pointerId) return;
      const dx = event.clientX - press.x;
      const dy = event.clientY - press.y;
      if (!press.dragging) {
        if (Math.hypot(dx, dy) < DRAG_AFTER) return;
        // A finger that moves before the hold ends is scrolling.
        if (press.type === 'touch' && !held) return end();
        press.dragging = true;
        column.toggleAttribute('data-dragging-character', true);
        latest.current.onDragStart();
      }
      latest.current.onDrag(dx, dy);
    };
    const up = (event: PointerEvent) => {
      if (!press || press.id !== event.pointerId) return;
      swallowClick = true;
      if (press.dragging) latest.current.onDrop(event.clientX - press.x, event.clientY - press.y);
      else latest.current.onTap(press.type);
      end();
    };
    const cancel = (event: PointerEvent) => {
      if (!press || press.id !== event.pointerId) return;
      if (press.dragging) latest.current.onDrop(event.clientX - press.x, event.clientY - press.y);
      end();
    };

    const down = (event: PointerEvent) => {
      swallowClick = false;
      if (event.button !== 0 || !isOn(hit, event)) return;
      event.stopPropagation();
      press = { id: event.pointerId, x: event.clientX, y: event.clientY, type: event.pointerType, dragging: false };
      // No text selection or callout behind the character.
      column.style.userSelect = 'none';
      column.style.setProperty('-webkit-user-select', 'none');
      if (event.pointerType === 'touch') hold = setTimeout(() => (held = true), TOUCH_HOLD_MS);
      else event.preventDefault();
      window.addEventListener('pointermove', move);
      window.addEventListener('pointerup', up);
      window.addEventListener('pointercancel', cancel);
    };
    const track = (event: PointerEvent) => {
      if (press || event.pointerType === 'touch') return;
      const controls = event.target !== hit && hit.parentElement?.contains(event.target as Node);
      // Moving onto the controls must not start hiding them.
      if (controls) over = false;
      else hover(isOn(hit, event));
      if (controls) column.removeAttribute('data-over-character');
    };
    const leave = () => hover(false);
    const click = (event: MouseEvent) => {
      // The press was on the character, not on the link or button under it.
      if (!swallowClick) return;
      swallowClick = false;
      event.preventDefault();
      event.stopPropagation();
    };
    const doubleClick = (event: MouseEvent) => {
      if (!isOn(hit, event)) return;
      event.preventDefault();
      event.stopPropagation();
      latest.current.onDoubleClick();
    };
    const touchMove = (event: TouchEvent) => {
      if (held) event.preventDefault();
    };
    const menu = (event: Event) => {
      if (press) event.preventDefault();
    };

    column.addEventListener('pointerdown', down, true);
    column.addEventListener('pointermove', track, true);
    column.addEventListener('pointerleave', leave);
    column.addEventListener('click', click, true);
    column.addEventListener('dblclick', doubleClick, true);
    column.addEventListener('contextmenu', menu, true);
    // Registered up front and not passive, so a held drag can stop scrolling.
    column.addEventListener('touchmove', touchMove, { passive: false });
    return () => {
      end();
      column.removeAttribute('data-over-character');
      column.removeEventListener('pointerdown', down, true);
      column.removeEventListener('pointermove', track, true);
      column.removeEventListener('pointerleave', leave);
      column.removeEventListener('click', click, true);
      column.removeEventListener('dblclick', doubleClick, true);
      column.removeEventListener('contextmenu', menu, true);
      column.removeEventListener('touchmove', touchMove);
    };
  }, [hitRef]);
}
