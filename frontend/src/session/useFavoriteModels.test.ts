import { describe, expect, it, vi } from 'vitest';
import { memoryStore } from '../store/servers';
import { createFavoritesController, loadFavoriteCache, saveFavoriteCache, toggleFavoriteId } from './useFavoriteModels';

function setup(
  api: { getFavoriteModels: () => Promise<string[]>; setFavoriteModels: (ids: string[]) => Promise<string[]> },
  initial: string[] = [],
  onSaveError?: (error: unknown) => void,
) {
  const store = memoryStore();
  let ids = initial;
  const set = vi.fn((next: string[]) => {
    ids = next;
  });
  const controller = createFavoritesController({ api, store, serverId: 's1', get: () => ids, set, onSaveError });
  return { controller, store, set, ids: () => ids };
}

describe('favorite model helpers', () => {
  it('toggles base ids regardless of effort suffix', () => {
    expect(toggleFavoriteId([], 'codex/gpt-5-high')).toEqual(['codex/gpt-5']);
    expect(toggleFavoriteId(['codex/gpt-5', 'wirellm/smart'], 'codex/gpt-5-low')).toEqual(['wirellm/smart']);
  });

  it('caches per server and ignores corrupt entries', () => {
    const store = memoryStore();
    saveFavoriteCache(store, 'a', ['x/y']);
    expect(loadFavoriteCache(store, 'a')).toEqual(['x/y']);
    expect(loadFavoriteCache(store, 'b')).toEqual([]);
    store.setItem('mahcode.favoriteModels.v1.c', '{bad');
    expect(loadFavoriteCache(store, 'c')).toEqual([]);
  });
});

describe('createFavoritesController', () => {
  it('applies a toggle optimistically and adopts the server list', async () => {
    const api = { getFavoriteModels: vi.fn(), setFavoriteModels: vi.fn(async () => ['wirellm/smart', 'codex/gpt-5']) };
    const { controller, store, set, ids } = setup(api, ['wirellm/smart']);
    const pending = controller.toggle('codex/gpt-5-high');
    expect(set).toHaveBeenCalledWith(['wirellm/smart', 'codex/gpt-5']);
    expect(api.setFavoriteModels).toHaveBeenCalledWith(['wirellm/smart', 'codex/gpt-5']);
    await pending;
    expect(ids()).toEqual(['wirellm/smart', 'codex/gpt-5']);
    expect(loadFavoriteCache(store, 's1')).toEqual(['wirellm/smart', 'codex/gpt-5']);
  });

  it('reverts when saving fails', async () => {
    const api = { getFavoriteModels: vi.fn(), setFavoriteModels: vi.fn(async () => Promise.reject(new Error('offline'))) };
    const onSaveError = vi.fn();
    const { controller, ids, store } = setup(api, ['wirellm/smart'], onSaveError);
    await controller.toggle('wirellm/smart');
    expect(ids()).toEqual(['wirellm/smart']);
    expect(loadFavoriteCache(store, 's1')).toEqual(['wirellm/smart']);
    expect(onSaveError).toHaveBeenCalledTimes(1);
  });

  it('refreshes from the server and keeps the cache when the request fails', async () => {
    const ok = setup({ getFavoriteModels: async () => ['a/b'], setFavoriteModels: vi.fn() });
    await ok.controller.refresh();
    expect(ok.ids()).toEqual(['a/b']);
    const failing = setup({ getFavoriteModels: async () => Promise.reject(new Error('404')), setFavoriteModels: vi.fn() }, ['x/y']);
    await failing.controller.refresh();
    expect(failing.ids()).toEqual(['x/y']);
  });

  it('ignores a stale refresh that resolves after a toggle', async () => {
    let resolveGet: (ids: string[]) => void = () => {};
    const api = {
      getFavoriteModels: () => new Promise<string[]>((resolve) => (resolveGet = resolve)),
      setFavoriteModels: vi.fn(async (next: string[]) => next),
    };
    const { controller, ids } = setup(api);
    const refresh = controller.refresh();
    await controller.toggle('a/b');
    resolveGet([]);
    await refresh;
    expect(ids()).toEqual(['a/b']);
  });
});
