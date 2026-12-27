// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { EngineState } from '../../api/engines';
import type { ModelInfo } from '../../api/types';
import { createEngineStatusController, EngineStatusContext, type EngineStatuses } from '../../session/useEngineStatus';
import { ModelPicker } from './ModelPicker';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const model = (id: string, name: string): ModelInfo => ({ id, name, provider: id.split('/')[0]!, status: 'discovered', isActive: false });
const MODELS = [model('claude-code/opus', 'Claude Opus'), model('codex/default', 'Codex Default'), model('wirellm/main', 'WireLLM Main')];
const FAVORITES = { ids: ['claude-code/opus', 'wirellm/main'], toggle: vi.fn() };
const signedOut: EngineState = { id: 'claude-code', status: 'signed_out', login_command: 'claude auth login' };

let root: Root | null = null;
afterEach(async () => {
  await act(async () => root?.unmount());
  root = null;
  document.body.innerHTML = '';
});

async function open(engines: EngineState[], extra: Partial<EngineStatuses> = {}, value = 'claude-code/opus') {
  const onChange = vi.fn();
  const context: EngineStatuses = { engines, refresh: vi.fn(), check: vi.fn(async () => engines), ...extra };
  const container = document.body.appendChild(document.createElement('div'));
  root = createRoot(container);
  const render = async (next: EngineStatuses) =>
    act(async () => {
      root!.render(
        <EngineStatusContext.Provider value={next}>
          <ModelPicker models={MODELS} value={value} onChange={onChange} favorites={FAVORITES} />
        </EngineStatusContext.Provider>,
      );
    });
  await render(context);
  await act(async () => container.querySelector('button')!.click());
  return { onChange, context, render, container };
}

const providers = () => [...document.querySelectorAll('[aria-label="Providers"] [role="option"]')].map((e) => e.textContent);
const rows = () => [...document.querySelectorAll('[role="listbox"] [role="option"][title]')].map((e) => e.getAttribute('title'));
const button = (label: string) => [...document.querySelectorAll('button')].find((b) => b.textContent?.includes(label))!;
const type = async (text: string) => {
  const input = document.querySelector<HTMLInputElement>('input[aria-label="Search models"]')!;
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, text);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
};

describe('a signed-out tool in the picker', () => {
  it('stays listed with its sign-in help instead of models, and keeps the chat’s choice', async () => {
    const { onChange, context, container } = await open([signedOut]);
    expect(context.refresh).toHaveBeenCalled();
    expect(providers()).toContain('Claude CodeNot signed in');
    const text = document.body.textContent!;
    expect(text).toContain('Claude Code is installed but not signed in.');
    expect(text).toContain('claude auth login');
    expect(text).toContain('Signing in to the Claude desktop app doesn’t sign in Claude Code.');
    expect(button('Copy')).toBeDefined();
    expect(rows()).toEqual([]);
    expect(container.querySelector('button')!.textContent).toContain('Claude Opus');
    expect(onChange).not.toHaveBeenCalled();
  });

  it('offers none of its models in search or favourites', async () => {
    await open([signedOut], {}, 'wirellm/main');
    await type('claude');
    expect(rows()).toEqual([]);
    await type('');
    await act(async () => button('Favorites').click());
    expect(rows()).toEqual(['wirellm/main']);
    expect(providers()[0]).toBe('Favorites1');
  });

  it('shows the models once Check again finds it signed in', async () => {
    const ready: EngineState[] = [{ id: 'claude-code', status: 'ready' }];
    const check = vi.fn(async () => ready);
    const { context, render } = await open([signedOut], { check });
    await act(async () => button('Check again').click());
    expect(check).toHaveBeenCalled();
    await render({ ...context, engines: ready });
    expect(rows()).toEqual(['claude-code/opus']);
    expect(document.body.textContent).not.toContain('not signed in');
  });

  it('says so when it is still signed out, or could not be checked', async () => {
    const check = vi.fn(async () => [signedOut]);
    const { context, render } = await open([signedOut], { check });
    await act(async () => button('Check again').click());
    expect(document.body.textContent).toContain('Still not signed in.');
    await render({ ...context, check: async () => Promise.reject(new Error('offline')) });
    await act(async () => button('Check again').click());
    expect(document.body.textContent).toContain('Couldn’t check.');
  });

  it('leaves models alone when the status is unknown or ready', async () => {
    await open([{ id: 'claude-code', status: 'installed' }, { id: 'codex', status: 'ready' }]);
    expect(rows()).toEqual(['claude-code/opus']);
    expect(providers()).toContain('Claude Code1');
  });

  it('moves to a listed tool when the open one turns out to be uninstalled', async () => {
    const { context, render } = await open([signedOut]);
    await render({ ...context, engines: [{ id: 'claude-code', status: 'not_found' }] });
    expect(rows().length).toBeGreaterThan(0);
  });

  it('drops an uninstalled tool even if its models are still cached', async () => {
    await open([{ id: 'claude-code', status: 'not_found' }]);
    expect(providers().join()).not.toContain('Claude Code');
    await type('claude');
    expect(rows()).toEqual([]);
  });

  it('starts one-click connect and refreshes when connected', async () => {
    const ready: EngineState[] = [{ id: 'claude-code', status: 'ready' }];
    const check = vi.fn(async () => ready);
    const connect = vi.fn(async () => ({ engine: 'claude-code' as const, phase: 'connected' as const }));
    const { context, render } = await open([signedOut], { check, connect });
    await act(async () => button('Connect').click());
    expect(connect).toHaveBeenCalledWith('claude-code');
    expect(check).toHaveBeenCalled();
    await render({ ...context, engines: ready });
    expect(rows()).toEqual(['claude-code/opus']);
  });
});

describe('engine status controller', () => {
  const view = (status: EngineState['status'], checking = false) => ({ engines: [{ id: 'codex' as const, status }], checking });

  it('follows a running check and reloads models only when a tool changes', async () => {
    vi.useFakeTimers();
    const answers = [view('signed_out', true), view('ready')];
    const changed = vi.fn();
    const set = vi.fn();
    const controller = createEngineStatusController({
      get: async () => answers.shift() ?? view('ready'),
      check: async () => view('ready'),
      set,
      onModelsChanged: changed,
    });
    controller.refresh();
    await vi.advanceTimersByTimeAsync(2000);
    expect(set).toHaveBeenCalledTimes(2);
    expect(changed).toHaveBeenCalledTimes(1);
    controller.refresh();
    await vi.advanceTimersByTimeAsync(2000);
    expect(changed).toHaveBeenCalledTimes(1);
    controller.dispose();
    vi.useRealTimers();
  });

  it('keeps what it knows when the daemon cannot be asked', async () => {
    const set = vi.fn();
    const controller = createEngineStatusController({
      get: () => Promise.reject(new Error('offline')),
      check: () => Promise.reject(new Error('offline')),
      set,
      onModelsChanged: vi.fn(),
    });
    controller.refresh();
    await expect(controller.check()).rejects.toThrow('offline');
    expect(set).not.toHaveBeenCalled();
  });
});

describe('a sign-in the daemon cannot finish alone', () => {
  const job = (sign_in: object) => ({ engine: 'claude-code' as const, phase: 'signing_in' as const, message: 'Use the link.', sign_in });
  const link = () => document.querySelector<HTMLAnchorElement>('a[target="_blank"]');

  it('shows the link and sends the pasted code', async () => {
    const connect = vi.fn(async () => job({ url: 'https://claude.ai/oauth/authorize?s', accepts_code: true, this_computer_only: false }) as never);
    const connectCode = vi.fn(async () => job({ url: 'https://claude.ai/oauth/authorize?s', accepts_code: false, this_computer_only: false }) as never);
    await open([signedOut], { connect, connectCode });
    await act(async () => button('Connect').click());
    expect(link()?.href).toBe('https://claude.ai/oauth/authorize?s');
    const input = document.querySelector<HTMLInputElement>('input[aria-label="Sign-in code"]')!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, ' abc#def ');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    await act(async () => button('Send code').click());
    expect(connectCode).toHaveBeenCalledWith('claude-code', 'abc#def');
  });

  it('shows a one-time code, and says when a link only works on that computer', async () => {
    const connect = vi.fn(async () => job({ url: 'https://auth.openai.com/codex/device', user_code: 'AB12-CDE34', accepts_code: false, this_computer_only: true }) as never);
    await open([signedOut], { connect });
    await act(async () => button('Connect').click());
    expect(document.body.textContent).toContain('AB12-CDE34');
    expect(document.body.textContent).toContain('only works in a browser on the computer running mahcode');
    expect(document.querySelector('input[aria-label="Sign-in code"]')).toBeNull();
  });
});
