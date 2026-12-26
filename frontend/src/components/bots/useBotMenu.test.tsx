// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BotView } from '../../api/bots';
import { BotForkContext } from './BotPreferences';
import { useBotMenu } from './useBotMenu';

const copyTextMock = vi.fn(async (_text: string) => true);
const toastMock = vi.fn();

vi.mock('../../lib/clipboard', () => ({
  copyText: (text: string) => copyTextMock(text),
}));
vi.mock('../ui/Toast', () => ({
  toast: (...args: unknown[]) => toastMock(...args),
}));

Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });

const sampleBot = {
  id: 'b-1',
  kind: 'project',
  project_id: 'p-1',
  session_id: 's-1',
  name: 'Release Bot',
  icon: 'bot',
  color: 'purple',
  instructions: 'Ship it',
  auto_compact_on_idle: true,
  keep_recent_turns: 3,
  created_at: 1,
  updated_at: 1,
  status: 'idle',
  unread: false,
  attention: null,
  context_tokens: null,
  selected_model: null,
  managed_session_count: 0,
  schedule_count: 0,
  latest_checkpoint: null,
} as unknown as BotView;

function Harness() {
  const { onMenu, menu } = useBotMenu();
  return (
    <>
      <button type="button" onClick={() => onMenu(sampleBot)({ x: 10, y: 10 })}>
        Open
      </button>
      {menu}
    </>
  );
}

let root: Root | null = null;

beforeEach(() => {
  copyTextMock.mockReset();
  copyTextMock.mockResolvedValue(true);
  toastMock.mockReset();
});

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  document.body.innerHTML = '';
});

describe('useBotMenu', () => {
  it('always offers Copy bot name and shows a toast after copying', async () => {
    const container = document.body.appendChild(document.createElement('div'));
    root = createRoot(container);
    act(() => root!.render(<Harness />));

    act(() => container.querySelector('button')!.click());
    const menuItems = [...document.querySelectorAll('[role="menuitem"]')];
    expect(menuItems.map((el) => el.textContent)).toEqual(['Copy bot name']);

    await act(async () => {
      (menuItems[0] as HTMLElement).click();
    });

    expect(copyTextMock).toHaveBeenCalledWith('Release Bot');
    expect(toastMock).toHaveBeenCalledWith('Bot name copied', 'info');
  });

  it('shows an error toast when copying fails', async () => {
    copyTextMock.mockResolvedValue(false);
    const container = document.body.appendChild(document.createElement('div'));
    root = createRoot(container);
    act(() => root!.render(<Harness />));

    act(() => container.querySelector('button')!.click());
    const item = document.querySelector('[role="menuitem"]') as HTMLElement;
    await act(async () => {
      item.click();
    });

    expect(toastMock).toHaveBeenCalledWith('Could not copy', 'error');
  });

  it('offers Fork bot when BotForkContext is provided and invokes it with the bot', () => {
    const onFork = vi.fn();
    const container = document.body.appendChild(document.createElement('div'));
    root = createRoot(container);
    act(() =>
      root!.render(
        <BotForkContext.Provider value={onFork}>
          <Harness />
        </BotForkContext.Provider>,
      ),
    );

    act(() => container.querySelector('button')!.click());
    const menuItems = [...document.querySelectorAll('[role="menuitem"]')];
    expect(menuItems.map((el) => el.textContent)).toEqual(['Copy bot name', 'Fork bot']);

    act(() => (menuItems[1] as HTMLElement).click());
    expect(onFork).toHaveBeenCalledWith(sampleBot);
    expect(document.querySelector('[role="menu"]')).toBeNull();
  });
});
