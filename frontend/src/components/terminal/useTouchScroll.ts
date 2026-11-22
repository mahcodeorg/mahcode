import type { Terminal } from '@xterm/xterm';
import { useEffect, useRef, type RefObject } from 'react';
import {
  accumulateScroll,
  altScrollSequence,
  momentumStep,
  pushSample,
  releaseVelocity,
  TAP_SLOP_PX,
  type TouchSample,
} from '../../lib/termTouch';

export interface TouchScrollOptions {
  enabled: boolean;
  getTerm: () => Terminal | null;
  /** Short tap without movement: focus the terminal (opens the keyboard). */
  onTap?: () => void;
  /** Two-finger pinch; `scale` is relative to the pinch start. */
  onPinch?: (phase: 'start' | 'move' | 'end', scale: number) => void;
}

/** Rendered row height in CSS px (screen height / rows), with a font-based fallback. */
function cellHeight(term: Terminal): number {
  const screen = term.element?.querySelector<HTMLElement>('.xterm-screen');
  const h = screen?.getBoundingClientRect().height ?? 0;
  if (h > 0 && term.rows > 0) return h / term.rows;
  return (term.options.fontSize ?? 13) * (term.options.lineHeight ?? 1);
}

/**
 * Scrolls `lines` (positive = toward newer output). In the normal buffer this
 * moves the scrollback viewport. The alternate screen (vim, less, htop, agent
 * TUIs) has no scrollback, so the gesture goes to the app instead:
 * - mouse tracking on: a synthetic one-line wheel event on xterm's element,
 *   which xterm encodes in whatever mouse protocol the app negotiated;
 * - mouse tracking off: Up/Down arrow keys through `term.input`, i.e. the same
 *   onData path as typed input (what xterm itself does for a real wheel).
 */
function scrollTerm(term: Terminal, lines: number, point: { x: number; y: number }): void {
  if (lines === 0) return;
  if (term.buffer.active.type !== 'alternate') {
    term.scrollLines(lines);
    return;
  }
  if (term.modes.mouseTrackingMode !== 'none' && term.element) {
    const count = Math.min(Math.abs(lines), 20);
    for (let i = 0; i < count; i++) {
      term.element.dispatchEvent(
        new WheelEvent('wheel', {
          deltaY: lines < 0 ? -1 : 1,
          deltaMode: WheelEvent.DOM_DELTA_LINE,
          clientX: point.x,
          clientY: point.y,
          bubbles: true,
          cancelable: true,
        }),
      );
    }
    return;
  }
  const seq = altScrollSequence(lines, term.modes.applicationCursorKeysMode);
  if (seq) term.input(seq, true);
}

function distance(a: Touch, b: Touch): number {
  return Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY);
}

/**
 * One-finger vertical drag scrolls the terminal (with inertial momentum after
 * release), two fingers pinch-zoom, a tap focuses. Listeners run in the
 * capture phase and only `preventDefault` a move once it is a real drag, so
 * taps still reach xterm and the page/overlay never rubber-bands.
 */
export function useTouchScroll(target: RefObject<HTMLElement | null>, options: TouchScrollOptions): void {
  const optsRef = useRef(options);
  optsRef.current = options;
  const { enabled } = options;

  useEffect(() => {
    const el = target.current;
    if (!enabled || !el) return;

    let mode: 'idle' | 'pending' | 'drag' | 'pinch' | 'done' = 'idle';
    let startX = 0;
    let startY = 0;
    let lastY = 0;
    let remainder = 0;
    let samples: TouchSample[] = [];
    let point = { x: 0, y: 0 };
    let pinchStart = 0;
    let frame = 0;

    const stopMomentum = () => {
      if (frame) cancelAnimationFrame(frame);
      frame = 0;
    };

    const apply = (deltaPx: number): number => {
      const term = optsRef.current.getTerm();
      if (!term) return 0;
      const acc = accumulateScroll(remainder, deltaPx, cellHeight(term));
      remainder = acc.remainder;
      scrollTerm(term, acc.lines, point);
      return acc.lines;
    };

    const atEdge = (velocity: number): boolean => {
      const buf = optsRef.current.getTerm()?.buffer.active;
      if (!buf) return true;
      return velocity < 0 ? buf.viewportY <= 0 : buf.viewportY >= buf.baseY;
    };

    const coast = (initial: number) => {
      let velocity = initial;
      let last = performance.now();
      const tick = (now: number) => {
        const step = momentumStep(velocity, now - last);
        last = now;
        velocity = step.velocity;
        apply(step.distance);
        if (velocity === 0 || atEdge(velocity)) {
          frame = 0;
          return;
        }
        frame = requestAnimationFrame(tick);
      };
      frame = requestAnimationFrame(tick);
    };

    const onStart = (e: TouchEvent) => {
      stopMomentum();
      if (e.touches.length >= 2) {
        if (mode === 'pinch') return;
        mode = 'pinch';
        pinchStart = distance(e.touches[0]!, e.touches[1]!);
        optsRef.current.onPinch?.('start', 1);
        return;
      }
      if (mode !== 'idle') return;
      const t = e.touches[0]!;
      mode = 'pending';
      startX = t.clientX;
      startY = lastY = t.clientY;
      point = { x: t.clientX, y: t.clientY };
      remainder = 0;
      samples = [{ t: e.timeStamp, y: t.clientY }];
    };

    const onMove = (e: TouchEvent) => {
      if (mode === 'pinch') {
        if (e.touches.length >= 2 && pinchStart > 0) {
          e.preventDefault();
          e.stopPropagation();
          optsRef.current.onPinch?.('move', distance(e.touches[0]!, e.touches[1]!) / pinchStart);
        }
        return;
      }
      if (mode !== 'pending' && mode !== 'drag') return;
      const t = e.touches[0];
      if (!t) return;
      if (mode === 'pending') {
        const dy = Math.abs(t.clientY - startY);
        if (dy < TAP_SLOP_PX && Math.abs(t.clientX - startX) < TAP_SLOP_PX) return;
        if (dy < Math.abs(t.clientX - startX)) {
          mode = 'done'; // horizontal swipe: not ours (lets xterm/browser have it)
          return;
        }
        mode = 'drag';
      }
      e.preventDefault();
      e.stopPropagation();
      point = { x: t.clientX, y: t.clientY };
      apply(lastY - t.clientY);
      lastY = t.clientY;
      samples = pushSample(samples, { t: e.timeStamp, y: t.clientY });
    };

    const onEnd = (e: TouchEvent) => {
      if (mode === 'pinch') {
        if (e.touches.length < 2) {
          optsRef.current.onPinch?.('end', 1);
          mode = e.touches.length === 0 ? 'idle' : 'done';
        }
        return;
      }
      if (e.touches.length > 0) return;
      if (mode === 'pending' && e.type === 'touchend') {
        optsRef.current.onTap?.();
      } else if (mode === 'drag') {
        e.stopPropagation();
        const term = optsRef.current.getTerm();
        // No fling in the alternate screen: each line there is a keystroke.
        if (term && term.buffer.active.type !== 'alternate') {
          const v = releaseVelocity(samples, e.timeStamp);
          if (v !== 0 && !atEdge(v)) coast(v);
        }
      }
      mode = 'idle';
    };

    const capture = { capture: true, passive: false } as const;
    el.addEventListener('touchstart', onStart, capture);
    el.addEventListener('touchmove', onMove, capture);
    el.addEventListener('touchend', onEnd, capture);
    el.addEventListener('touchcancel', onEnd, capture);
    return () => {
      stopMomentum();
      el.removeEventListener('touchstart', onStart, capture);
      el.removeEventListener('touchmove', onMove, capture);
      el.removeEventListener('touchend', onEnd, capture);
      el.removeEventListener('touchcancel', onEnd, capture);
    };
  }, [enabled, target]);
}
