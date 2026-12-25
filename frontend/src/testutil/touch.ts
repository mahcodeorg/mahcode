import { act } from 'react';

/** A one-finger touch event with a controllable clock, for happy-dom. */
export function touch(target: Element, type: string, x: number, y: number, at = 0, fingers = 1): Event {
  const event = new Event(type, { bubbles: true, cancelable: true });
  const touches = type === 'touchend' || type === 'touchcancel' ? [] : Array.from({ length: fingers }, () => ({ clientX: x, clientY: y }));
  Object.defineProperty(event, 'touches', { value: touches });
  Object.defineProperty(event, 'timeStamp', { value: at });
  act(() => void target.dispatchEvent(event));
  return event;
}

/** A finger moving in a straight line, slowly enough not to count as a flick. */
export function swipe(target: Element, from: [number, number], to: [number, number]) {
  touch(target, 'touchstart', from[0], from[1], 0);
  for (let step = 1; step <= 5; step += 1) {
    const at = (value: 0 | 1) => from[value] + ((to[value] - from[value]) * step) / 5;
    touch(target, 'touchmove', at(0), at(1), step * 60);
  }
  touch(target, 'touchend', to[0], to[1], 600);
}
