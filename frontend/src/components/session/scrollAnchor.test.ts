// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from 'vitest';
import { ANCHOR_SKIP, anchorShift, captureAnchor } from './scrollAnchor';

afterEach(() => {
  document.body.innerHTML = '';
});

/** A scroller whose boxes are placed by hand, in content coordinates. */
function layout() {
  const scroller = document.body.appendChild(document.createElement('div'));
  const state = { scrollTop: 0 };
  Object.defineProperty(scroller, 'scrollTop', { get: () => state.scrollTop });
  scroller.getBoundingClientRect = () => new DOMRect(0, 0, 100, 500);
  const box = (parent: Element, top: number, height: number) => {
    const el = parent.appendChild(document.createElement('div'));
    const at = { top, height };
    el.getBoundingClientRect = () => new DOMRect(0, at.top - state.scrollTop, 100, at.height);
    return { el, at };
  };
  return { scroller, state, box };
}

describe('scroll anchor', () => {
  it('holds the content inside a turn, not the turn that grows around it', () => {
    const { scroller, box } = layout();
    const list = box(scroller, 0, 400);
    const turn = box(list.el, 0, 400);
    const header = box(turn.el, 0, 20);
    header.el.setAttribute(ANCHOR_SKIP, '');
    const answer = box(turn.el, 20, 380);
    const anchor = captureAnchor(scroller, list.el);
    // An older message appears between the header and the answer.
    turn.at.height = 530;
    answer.at.top = 150;
    expect(anchorShift(scroller, anchor)).toBe(130);
  });

  it('reports no movement for the distance the reader scrolled since capture', () => {
    const { scroller, state, box } = layout();
    const list = box(scroller, 0, 2000);
    box(list.el, 0, 2000);
    state.scrollTop = 900;
    const anchor = captureAnchor(scroller, list.el);
    state.scrollTop = 700;
    expect(anchorShift(scroller, anchor)).toBe(0);
  });

  it('falls back to an outer element when the inner one is re-rendered', () => {
    const { scroller, box } = layout();
    const list = box(scroller, 0, 400);
    const turn = box(list.el, 0, 400);
    const inner = box(turn.el, 0, 400);
    const anchor = captureAnchor(scroller, list.el);
    inner.el.remove();
    turn.at.top = 60;
    expect(anchorShift(scroller, anchor)).toBe(60);
  });

  it('is null when nothing it held is mounted', () => {
    const { scroller, box } = layout();
    const list = box(scroller, 0, 400);
    const turn = box(list.el, 0, 400);
    const anchor = captureAnchor(scroller, list.el);
    turn.el.remove();
    expect(anchorShift(scroller, anchor)).toBeNull();
  });
});
