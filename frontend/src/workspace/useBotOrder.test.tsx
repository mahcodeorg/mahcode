// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it, vi } from 'vitest';
import { ApiError } from '../api/errors';
import type { ApiClient } from '../api/http';
import type { UiStateDocument } from '../api/uiState';
import type { MahcodeSocket } from '../api/ws';
import { defaultUiStateDocument } from '../store/sidebarPrefs';
import { useBotOrder } from './useBotOrder';
import { useUiStateSync } from './useUiStateSync';

const KNOWN = ['a', 'b', 'c'];

/** A daemon holding one UI-state document, with the real revision check. */
function daemon(initial: Partial<UiStateDocument> = {}) {
  const state = { doc: { ...defaultUiStateDocument(), revision: 1, ...initial }, fail: false };
  const request = vi.fn(async (method: string, _path: string, body?: { base_revision: number; patch: object }) => {
    if (method === 'GET') return state.doc;
    if (state.fail) throw new ApiError('disk full', 500);
    if (body!.base_revision !== state.doc.revision) throw new ApiError('revision_conflict', 409);
    state.doc = { ...state.doc, ...body!.patch, revision: state.doc.revision + 1 };
    return state.doc;
  });
  const api = { workspaceClient: () => ({ request }) } as unknown as ApiClient;
  return { state, api };
}

const socket = {
  connectionState: 'open',
  onState: () => () => undefined,
  onMessage: () => () => undefined,
} as unknown as MahcodeSocket;

async function mount(api: ApiClient) {
  const onError = vi.fn();
  const result = {} as ReturnType<typeof useBotOrder>;
  function Probe() {
    Object.assign(result, useBotOrder(useUiStateSync(api, socket), onError));
    return null;
  }
  const root = createRoot(document.createElement('div'));
  await act(async () => root.render(<Probe />));
  return { result, onError };
}

const settle = () => act(async () => new Promise((resolve) => setTimeout(resolve, 0)));

describe('useBotOrder', () => {
  it('shows a move at once and saves it, so a fresh client sees it', async () => {
    const d = daemon();
    const first = await mount(d.api);
    act(() => first.result.moveBot({ id: 'c', targetId: 'a', place: 'before' }, KNOWN));
    expect(first.result.order).toEqual(['c', 'a', 'b']);
    await settle();
    expect(d.state.doc.bot_order).toEqual(['c', 'a', 'b']);
    expect((await mount(d.api)).result.order).toEqual(['c', 'a', 'b']);
  });

  it('replays the move on the order another client saved first', async () => {
    const d = daemon({ bot_order: ['a', 'b', 'c'] });
    const { result, onError } = await mount(d.api);
    d.state.doc = { ...d.state.doc, revision: 2, bot_order: ['b', 'a', 'c'] };
    act(() => result.moveBot({ id: 'c', targetId: 'b', place: 'before' }, KNOWN));
    await settle();
    expect(d.state.doc.bot_order).toEqual(['c', 'b', 'a']);
    expect(result.order).toEqual(['c', 'b', 'a']);
    expect(onError).not.toHaveBeenCalled();
  });

  it('saves quick successive moves in turn', async () => {
    const d = daemon();
    const { result } = await mount(d.api);
    act(() => {
      result.moveBot({ id: 'c', targetId: 'a', place: 'before' }, KNOWN);
      result.moveBot({ id: 'b', targetId: 'c', place: 'before' }, KNOWN);
    });
    await settle();
    expect(d.state.doc.bot_order).toEqual(['b', 'c', 'a']);
    expect(result.order).toEqual(['b', 'c', 'a']);
  });

  it('rolls back and reports a failed save', async () => {
    const d = daemon({ bot_order: ['a', 'b', 'c'] });
    d.state.fail = true;
    const { result, onError } = await mount(d.api);
    act(() => result.moveBot({ id: 'c', targetId: 'a', place: 'before' }, KNOWN));
    await settle();
    expect(result.order).toEqual(['a', 'b', 'c']);
    expect(onError).toHaveBeenCalledWith(expect.stringContaining('disk full'));
  });
});
