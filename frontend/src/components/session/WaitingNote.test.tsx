// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { WaitingMessage } from '../../api/types';
import type { UserItem } from '../../session/state';
import { WaitingContext, WaitingNote } from './WaitingNote';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const item: UserItem = { kind: 'user', key: 'u2', text: 'also' };
const entry: WaitingMessage = { id: 'u2', content: 'also', can_force: true, forcing: false };

let dispose = () => {};
afterEach(() => dispose());

function render(waiting: WaitingMessage[], onForce = vi.fn(() => true), shown: UserItem = item) {
  const host = document.body.appendChild(document.createElement('div'));
  const root = createRoot(host);
  const draw = (list: WaitingMessage[]) =>
    act(() =>
      root.render(
        <WaitingContext.Provider value={{ waiting: list, onForce }}>
          <WaitingNote item={shown} />
        </WaitingContext.Provider>,
      ),
    );
  draw(waiting);
  dispose = () => {
    act(() => root.unmount());
    host.remove();
  };
  return { host, draw, onForce, button: () => host.querySelector('button') };
}

describe('WaitingNote', () => {
  it('offers to interrupt while the message waits, and only once', () => {
    const view = render([entry]);
    expect(view.host.textContent).toContain('Waiting for the current step to finish');
    expect(view.button()?.textContent).toContain('Interrupt and send now');
    act(() => view.button()!.click());
    act(() => view.button()!.click());
    expect(view.onForce).toHaveBeenCalledExactlyOnceWith('u2');
    expect(view.button()).toMatchObject({ disabled: true });
    expect(view.button()?.textContent).toContain('Interrupting');
  });

  it('goes away when the message is taken', () => {
    const view = render([entry]);
    view.draw([]);
    expect(view.host.textContent).toBe('');
  });

  it('shows another client that it was already asked', () => {
    expect(render([{ ...entry, forcing: true }]).button()).toMatchObject({ disabled: true });
  });

  it('can be tried again when the click could not be sent', () => {
    const view = render([entry], vi.fn(() => false));
    act(() => view.button()!.click());
    expect(view.button()).toMatchObject({ disabled: false });
  });

  it('has no button where the engine cannot be interrupted', () => {
    expect(render([{ ...entry, can_force: false }]).button()).toBeNull();
    dispose();
    const sending = render([], undefined, { ...item, delivery: 'steering' });
    expect(sending.button()).toBeNull();
    expect(sending.host.textContent).toContain('Waiting');
  });

  it('says a held message follows the compaction, counts the time, and can take it back', () => {
    vi.useFakeTimers();
    vi.setSystemTime(100_000);
    const onRemove = vi.fn();
    const onEdit = vi.fn();
    const host = document.body.appendChild(document.createElement('div'));
    const root = createRoot(host);
    act(() =>
      root.render(
        <WaitingContext.Provider
          value={{ waiting: [{ ...entry, can_force: false, after_compaction: true }], compacting: true, compactingSince: 88_000, onRemove, onEdit }}
        >
          <WaitingNote item={{ ...item, held: true }} />
        </WaitingContext.Provider>,
      ),
    );
    expect(host.querySelector('[role="status"]')?.textContent).toBe('Sending after compaction');
    expect(host.textContent).toContain('12s');
    const [edit, remove] = [...host.querySelectorAll('button')];
    // Narrow screens hide the words from sight only, so they still name the buttons.
    expect([edit, remove].map((b) => b!.textContent)).toEqual(['Edit', 'Remove']);
    expect(edit!.querySelector('span')?.className).toBe('max-sm:sr-only');
    act(() => edit!.click());
    act(() => remove!.click());
    expect(onEdit).toHaveBeenCalledWith('u2', 'also');
    expect(onRemove).toHaveBeenCalledWith('u2');
    act(() => root.unmount());
    host.remove();
    vi.useRealTimers();
  });

  it('renders amber quota_reset status with Edit, Remove, and Send now actions', () => {
    const onRemove = vi.fn();
    const onEdit = vi.fn();
    const onForce = vi.fn(() => true);
    const host = document.body.appendChild(document.createElement('div'));
    const root = createRoot(host);
    act(() =>
      root.render(
        <WaitingContext.Provider
          value={{
            waiting: [
              {
                ...entry,
                can_force: true,
                hold_reason: 'quota_reset',
                resume_at: '2026-12-26T17:25:00Z',
              },
            ],
            onRemove,
            onEdit,
            onForce,
          }}
        >
          <WaitingNote item={{ ...item, held: true }} />
        </WaitingContext.Provider>,
      ),
    );
    const status = host.querySelector('[role="status"]');
    expect(status?.textContent).toMatch(/^Queued · sends when quota resets at /);
    expect(status?.className).toContain('text-warn');
    const [edit, remove, sendNow] = [...host.querySelectorAll('button')];
    expect([edit, remove, sendNow].map((b) => b!.textContent)).toEqual(['Edit', 'Remove', 'Send now']);
    act(() => edit!.click());
    act(() => remove!.click());
    act(() => sendNow!.click());
    expect(onEdit).toHaveBeenCalledWith('u2', 'also');
    expect(onRemove).toHaveBeenCalledWith('u2');
    expect(onForce).toHaveBeenCalledWith('u2');
    act(() => root.unmount());
    host.remove();
  });
});
