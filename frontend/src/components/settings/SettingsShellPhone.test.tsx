// @vitest-environment happy-dom
// The settings shell below `md`: the slide-in section menu.
import { Palette } from 'lucide-react';
import { act, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BotView } from '../../api/bots';
import { BotSettingsForm } from '../session/overview/BotSettingsModal';
import { SettingsDialog } from './SettingsDialog';
import { SettingsShell } from './SettingsShell';

Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });

let root: Root | null = null;
const onClose = vi.fn();

beforeEach(() => {
  window.matchMedia = ((query: string) => ({
    matches: false,
    media: query,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia;
  const store = new Map<string, string>();
  Object.defineProperty(window, 'localStorage', {
    value: { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v) },
    configurable: true,
  });
  // A one-entry history whose traversal reports back like a browser's.
  let state: unknown = null;
  vi.spyOn(window.history, 'state', 'get').mockImplementation(() => state);
  vi.spyOn(window.history, 'pushState').mockImplementation((next) => void (state = next));
  vi.spyOn(window.history, 'back').mockImplementation(() => {
    window.setTimeout(() => {
      state = null;
      window.dispatchEvent(new PopStateEvent('popstate'));
    }, 0);
  });
  onClose.mockClear();
});

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  document.body.innerHTML = '';
  vi.restoreAllMocks();
});

const settle = () => act(() => new Promise<void>((resolve) => setTimeout(resolve, 20)));
const mount = async (node: React.ReactNode) => {
  root = createRoot(document.body.appendChild(document.createElement('div')));
  act(() => root!.render(node));
  await settle();
};
const q = <T extends HTMLElement = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const click = async (selector: string) => {
  act(() => q(selector).click());
  await settle();
};
const menuButton = () => q<HTMLButtonElement>('[aria-label="Open menu"]');
const expanded = () => menuButton().getAttribute('aria-expanded');
const title = () => q('[role="dialog"] h1').textContent;
const section = () => q('[data-settings-scroll]').dataset.section;
const navItem = (label: string) =>
  [...document.querySelectorAll<HTMLButtonElement>('nav button')].find((b) => b.textContent === label)!;
const choose = async (label: string) => {
  act(() => navItem(label).click());
  await settle();
};
const escape = async () => {
  act(() => void window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })));
  await settle();
};

/** A one-finger horizontal drag across the dialog panel. */
const swipe = async (fromX: number, toX: number, toY = 0) => {
  const target = q('[data-settings-scroll]');
  const send = (type: string, x: number, y: number) => {
    const touches = type === 'touchend' ? [] : [{ clientX: x, clientY: y }];
    const event = new Event(type, { bubbles: true, cancelable: true });
    Object.assign(event, { touches });
    target.dispatchEvent(event);
  };
  act(() => {
    send('touchstart', fromX, 0);
    send('touchmove', (fromX + toX) / 2, toY / 2);
    send('touchmove', toX, toY);
    send('touchend', toX, toY);
  });
  await settle();
};

const dialog = () => (
  <SettingsDialog
    server={{ id: 's', name: 'Local', baseUrl: 'http://127.0.0.1:1' }}
    version="0.0.0"
    connection="open"
    onClose={onClose}
    onManageServers={vi.fn()}
  />
);

describe('phone settings menu', () => {
  it('starts closed on General with the title said once', async () => {
    await mount(dialog());
    expect(title()).toBe('General');
    expect(section()).toBe('general');
    expect(expanded()).toBe('false');
    expect(q('aside').inert).toBe(true);
    expect(q('[data-settings-scroll]').className).toContain('[&_[data-section-title]]:sr-only');
    expect(q('[data-settings-scroll]').textContent).not.toContain('App');
  });

  it('points the menu out until it has been opened', async () => {
    await mount(dialog());
    expect(document.body.textContent).toContain('swipe right');
    await click('[aria-label="Open menu"]');
    expect(document.body.textContent).not.toContain('swipe right');
    act(() => root!.unmount());
    document.body.innerHTML = '';
    await mount(dialog());
    expect(document.body.textContent).not.toContain('swipe right');
  });

  it('opens with every section, headings and filter, and focuses the current one', async () => {
    await mount(dialog());
    await click('[aria-label="Open menu"]');
    expect(expanded()).toBe('true');
    const drawer = q('aside');
    expect(drawer.id).toBe(menuButton().getAttribute('aria-controls'));
    for (const text of ['Agents', 'Daemon', 'Quota', 'About']) expect(drawer.textContent).toContain(text);
    expect(drawer.querySelector('[aria-label="Filter settings"]')).not.toBeNull();
    expect(document.activeElement).toBe(navItem('General'));
  });

  it('closes on a choice, shows that section and keeps its URL', async () => {
    await mount(dialog());
    await click('[aria-label="Open menu"]');
    q('[data-settings-scroll]').scrollTop = 80;
    await choose('Keyboard');
    expect(expanded()).toBe('false');
    expect(section()).toBe('keyboard');
    expect(title()).toBe('Keyboard');
    expect(q('[data-settings-scroll]').scrollTop).toBe(0);
    expect(window.location.hash).toBe('#/settings/keyboard');
    expect(window.history.back).toHaveBeenCalledTimes(1);
    expect(document.activeElement).toBe(menuButton());
  });

  it('closes on a tap outside, on Escape and on the back button, keeping settings open', async () => {
    await mount(dialog());
    await click('[aria-label="Open menu"]');
    await click('[aria-label="Close menu"]');
    expect(expanded()).toBe('false');

    await click('[aria-label="Open menu"]');
    await escape();
    expect(expanded()).toBe('false');

    await click('[aria-label="Open menu"]');
    act(() => window.history.back());
    await settle();
    expect(expanded()).toBe('false');
    expect(onClose).not.toHaveBeenCalled();

    await escape();
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('opens and closes by swiping, and leaves scrolling alone', async () => {
    await mount(dialog());
    await swipe(40, 60, 300);
    expect(expanded()).toBe('false');
    await swipe(900, 1010);
    expect(expanded()).toBe('false');
    await swipe(40, 240);
    expect(expanded()).toBe('true');
    await swipe(240, 40);
    expect(expanded()).toBe('false');
  });

  it('shows no menu button when there is a single section', async () => {
    await mount(
      <SettingsShell
        ariaLabel="One"
        header={<span>One</span>}
        groups={[{ items: [{ id: 'a', label: 'Alone', icon: Palette, iconClass: '' }] }]}
        activeId="a"
        onSelect={vi.fn()}
        onClose={onClose}
      >
        <div />
      </SettingsShell>,
    );
    expect(title()).toBe('Alone');
    expect(document.querySelector('[aria-label="Open menu"]')).toBeNull();
    expect(document.querySelector('nav')).toBeNull();
  });

  it('keeps unsaved bot input across the menu and section switches', async () => {
    const bot = {
      id: 'b',
      kind: 'project',
      project_id: 'p',
      session_id: 's',
      name: 'Scout',
      icon: 'bot',
      color: 'purple',
      instructions: 'Look around',
      auto_compact_tokens: 200_000,
      keep_recent_turns: 5,
      managed_session_count: 0,
      status: 'idle',
      created_at: 1,
    } as unknown as BotView;
    function Harness() {
      const [models] = useState([]);
      return <BotSettingsForm bot={bot} models={models} onSave={vi.fn()} onClose={onClose} />;
    }
    await mount(<Harness />);
    const name = () => q<HTMLInputElement>('[data-settings-scroll] input[type="text"]');
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(name(), 'Renamed');
      name().dispatchEvent(new Event('input', { bubbles: true }));
    });
    expect(q('[role="dialog"]').textContent).toContain('Renamed');
    await click('[aria-label="Open menu"]');
    await choose('Avatar');
    expect(title()).toBe('Avatar');
    await click('[aria-label="Open menu"]');
    await choose('General');
    expect(name().value).toBe('Renamed');
    expect(q<HTMLButtonElement>('button[type="submit"]').disabled).toBe(false);
  });
});
