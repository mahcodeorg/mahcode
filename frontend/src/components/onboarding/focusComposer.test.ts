// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { focusComposer } from './focusComposer';

const box = () => {
  const textarea = document.createElement('textarea');
  textarea.setAttribute('aria-label', 'Message');
  document.body.append(textarea);
  return textarea;
};

describe('focusComposer', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => {
    vi.useRealTimers();
    document.body.innerHTML = '';
  });

  it('waits for the box, then follows it when the chat replaces it', () => {
    focusComposer();
    const first = box();
    vi.advanceTimersByTime(100);
    expect(document.activeElement).toBe(first);
    first.remove();
    const second = box();
    vi.advanceTimersByTime(100);
    expect(document.activeElement).toBe(second);
  });

  it('leaves the focus alone once the person has moved on', () => {
    const composer = box();
    focusComposer();
    const other = document.body.appendChild(document.createElement('button'));
    other.focus();
    vi.advanceTimersByTime(1000);
    expect(document.activeElement).toBe(other);
    expect(document.activeElement).not.toBe(composer);
  });
});
