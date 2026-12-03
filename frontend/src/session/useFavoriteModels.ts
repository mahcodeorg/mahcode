import { createContext, useEffect, useMemo, useRef, useState } from 'react';
import type { ApiClient } from '../api/http';
import { baseModelId } from '../lib/modelProviders';
import { browserStore, type KeyValueStore } from '../store/servers';
import { toast } from '../components/ui/Toast';

/** Favorite models as consumed by the model picker. */
export interface FavoriteModels {
  /** Base model ids (no effort suffix), in pin order. */
  ids: string[];
  /** Pins or unpins a model (any effort variant id is accepted). */
  toggle: (id: string) => void;
  /** Re-reads the list from the server (called when the picker opens). */
  refresh?: () => void;
}

/** Workspace-wide favorites for the connected server; pickers fall back to it. */
export const FavoriteModelsContext = createContext<FavoriteModels | null>(null);

const CACHE_PREFIX = 'mahcode.favoriteModels.v1.';

export function loadFavoriteCache(store: KeyValueStore | null, serverId: string): string[] {
  try {
    const raw = store?.getItem(CACHE_PREFIX + serverId);
    const parsed: unknown = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? parsed.filter((id): id is string => typeof id === 'string') : [];
  } catch {
    return [];
  }
}

export function saveFavoriteCache(store: KeyValueStore | null, serverId: string, ids: string[]): void {
  try {
    store?.setItem(CACHE_PREFIX + serverId, JSON.stringify(ids));
  } catch {
    /* storage full or unavailable: the server copy stays authoritative */
  }
}

/** Adds the base id of `id` when absent, removes it when present. */
export function toggleFavoriteId(ids: readonly string[], id: string): string[] {
  const base = baseModelId(id);
  return ids.includes(base) ? ids.filter((x) => x !== base) : [...ids, base];
}

type FavoritesApi = Pick<ApiClient, 'getFavoriteModels' | 'setFavoriteModels'>;

/**
 * Framework-free favorites logic: optimistic toggle with revert on error,
 * cache in `store` per server, and last-write-wins against stale responses.
 */
export function createFavoritesController({
  api,
  store,
  serverId,
  get,
  set,
  onSaveError,
}: {
  api: FavoritesApi;
  store: KeyValueStore | null;
  serverId: string;
  get: () => string[];
  set: (ids: string[]) => void;
  /** Called when saving a toggle failed and it was reverted. */
  onSaveError?: (error: unknown) => void;
}) {
  let seq = 0;
  const apply = (ids: string[]) => {
    set(ids);
    saveFavoriteCache(store, serverId, ids);
  };
  return {
    refresh(): Promise<void> {
      const ticket = ++seq;
      return api.getFavoriteModels().then(
        (ids) => {
          if (ticket === seq) apply(ids);
        },
        () => {
          /* older daemon or offline: keep the cached list */
        },
      );
    },
    toggle(id: string): Promise<void> {
      const previous = get();
      const next = toggleFavoriteId(previous, id);
      const ticket = ++seq;
      apply(next);
      return api.setFavoriteModels(next).then(
        (ids) => {
          if (ticket === seq) apply(ids);
        },
        (error: unknown) => {
          if (ticket === seq) apply(previous);
          onSaveError?.(error);
        },
      );
    },
  };
}

/** Favorites for one server, rendered instantly from the local cache and synced with the daemon. */
export function useFavoriteModels(api: FavoritesApi, serverId: string): FavoriteModels {
  const [ids, setIds] = useState<string[]>(() => loadFavoriteCache(browserStore(), serverId));
  const idsRef = useRef(ids);
  idsRef.current = ids;

  const controller = useMemo(
    () =>
      createFavoritesController({
        api,
        store: browserStore(),
        serverId,
        get: () => idsRef.current,
        set: (next) => {
          idsRef.current = next;
          setIds(next);
        },
        onSaveError: (error) => {
          const detail = error instanceof Error && error.message ? `: ${error.message}` : '';
          toast(`Couldn't save favorite models${detail}`, 'error');
        },
      }),
    [api, serverId],
  );

  useEffect(() => {
    void controller.refresh();
  }, [controller]);

  return useMemo(
    () => ({ ids, toggle: (id: string) => void controller.toggle(id), refresh: () => void controller.refresh() }),
    [ids, controller],
  );
}
