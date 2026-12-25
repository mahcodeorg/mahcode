// @vitest-environment happy-dom
// The real path to Settings: the whole workspace shell with a daemon that never
// answers, so only the shell itself is on screen.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import '../settings/SettingsDialog'; // lazy in the app: loaded up front here
import { Workspace } from './Workspace';

Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });

class SilentSocket {
  static CONNECTING = 0;
  static OPEN = 1;
  readyState = 0;
  send() {}
  close() {}
  addEventListener() {}
  removeEventListener() {}
}

let root: Root | null = null;
let desktop = false;

beforeEach(() => {
  vi.stubGlobal('fetch', () => new Promise<never>(() => undefined));
  vi.stubGlobal('WebSocket', SilentSocket);
  window.matchMedia = ((query: string) => ({
    matches: desktop && query.includes('min-width'),
    media: query,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia;
});

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  document.body.innerHTML = '';
  window.history.replaceState(null, '', '#/');
  vi.unstubAllGlobals();
});

function mount() {
  const container = document.body.appendChild(document.createElement('div'));
  root = createRoot(container);
  act(() =>
    root!.render(
      <Workspace
        server={{ id: 's', name: 'Local', baseUrl: 'http://127.0.0.1:1' }}
        version="0.0.0"
        onSwitchServer={() => undefined}
        onUpdateServer={() => undefined}
      />,
    ),
  );
}

const q = (selector: string) => document.querySelector<HTMLElement>(selector);
/** Also lets a lazily loaded dialog resolve. */
const click = (node: HTMLElement | null) =>
  act(async () => {
    node!.click();
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
const section = () => q('[role="dialog"][aria-label="Settings"] [data-settings-scroll]')?.dataset.section;

describe('opening Settings', () => {
  it('shows General from the phone sidebar', async () => {
    desktop = false;
    mount();
    await click(q('[aria-label="Open menu"]') ?? q('[aria-label="Open sidebar"]'));
    await click(q('button[aria-label="Settings"]'));
    expect(section()).toBe('general');
    expect(document.body.textContent).toContain('Send message');
  });

  it('shows General from the desktop left rail', async () => {
    desktop = true;
    mount();
    await click(q('button[aria-label="Settings"]'));
    expect(section()).toBe('general');
  });
});
