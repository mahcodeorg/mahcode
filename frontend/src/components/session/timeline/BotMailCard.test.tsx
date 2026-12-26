// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BotMailCard } from './BotMailCard';
import type { BotMail } from './botMail';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const mail: BotMail = { name: 'Nova', body: 'See [the list](https://example.com) **today**', keepLineBreaks: false };

let host: HTMLDivElement;
let root: Root;
let height: number;

beforeEach(() => {
  height = 200;
  vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockImplementation(() => height);
  host = document.body.appendChild(document.createElement('div'));
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.restoreAllMocks();
});

const render = (props: Partial<Parameters<typeof BotMailCard>[0]> = {}) =>
  act(() => root.render(<BotMailCard mail={mail} time="9:28 PM" {...props} />));
const toggle = () => host.querySelector<HTMLButtonElement>('button[aria-expanded]');
const letter = () => host.querySelector<HTMLElement>('header + div > div')!;
const click = (node: Element) => act(() => void node.dispatchEvent(new MouseEvent('click', { bubbles: true })));

describe('BotMailCard', () => {
  it('clamps a long letter and names it for screen readers', () => {
    render();
    expect(toggle()?.getAttribute('aria-label')).toBe('Message from Nova, 9:28 PM, collapsed');
    expect(letter().hasAttribute('data-clamped')).toBe(true);
    expect(letter().hasAttribute('inert')).toBe(true);
    expect(host.querySelector('strong')?.textContent).toBe('today');
  });

  it('opens and closes from the header and from the card, showing the text once', () => {
    render();
    click(toggle()!);
    expect(toggle()?.getAttribute('aria-expanded')).toBe('true');
    expect(toggle()?.getAttribute('aria-label')).toContain('expanded');
    expect(letter().hasAttribute('data-clamped')).toBe(false);
    expect(host.textContent!.split('See ').length).toBe(2);
    click(letter());
    expect(toggle()?.getAttribute('aria-expanded')).toBe('false');
    click(letter());
    expect(toggle()?.getAttribute('aria-expanded')).toBe('true');
  });

  it('does not toggle when a link or the sender button is clicked', () => {
    const onOpen = vi.fn();
    render({ onOpen });
    click(toggle()!);
    click(host.querySelector('a')!);
    click(host.querySelector('button[aria-label="Open Nova"]')!);
    expect(onOpen).toHaveBeenCalledTimes(1);
    expect(toggle()?.getAttribute('aria-expanded')).toBe('true');
  });

  it('shows a short letter whole, with nothing to expand', () => {
    height = 42;
    render();
    expect(toggle()).toBeNull();
    expect(letter().hasAttribute('data-clamped')).toBe(false);
    expect(host.querySelector('article')?.getAttribute('aria-label')).toBe('Message from Nova, 9:28 PM');
  });

  it('says a failed send loudly and a successful one quietly, with no decoration', () => {
    render({ sent: { state: 'sent', reply: false } });
    const status = (text: string) => [...host.querySelectorAll('header span')].find((node) => node.textContent === text);
    expect(status('Sent')?.className).not.toMatch(/border|bg-/);
    expect(host.querySelectorAll('svg[preserveAspectRatio], [style*="gradient(-45deg"]').length).toBe(0);
    render({ sent: { state: 'failed', error: 'disk is full', reply: false } });
    expect(status('Not delivered')?.className).toContain('text-danger');
    expect(host.querySelector('[role="alert"]')?.textContent).toBe('disk is full');
  });
});
