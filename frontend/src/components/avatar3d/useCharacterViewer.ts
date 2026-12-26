/**
 * The life of one live character: downloads the model, loads the viewer (and
 * with it three.js), and frees both when the chat changes. Until then, or when
 * anything fails, `status` says to show the picture.
 */
import { useEffect, useRef, useState, type RefObject } from 'react';
import type { ApiClient } from '../../api/http';
import type { Character3d } from './catalog';
import { silhouetteClip } from './silhouette';
import type { CharacterViewer } from './viewer/viewer';

export const RETRY_SECONDS = [5, 20, 60, 300];

const models = new Map<string, Promise<ArrayBuffer>>();
const animations = new Map<string, Promise<ArrayBuffer>>();

/** One download per model and server; a failure is forgotten, so it can be tried again. */
export function fetchModel(api: ApiClient, serverId: string, character: Character3d): Promise<ArrayBuffer> {
  const key = `${serverId}:${character.id}:${character.version}`;
  let pending = models.get(key);
  if (!pending) {
    pending = api.getCharacterModel(character.id);
    models.set(key, pending);
    pending.catch(() => models.delete(key));
  }
  return pending;
}

/** One download per clip and server; a failure is forgotten, so it can be tried again. */
export function fetchAnimation(api: ApiClient, serverId: string, clip: string): Promise<ArrayBuffer> {
  const key = `${serverId}:${clip}`;
  let pending = animations.get(key);
  if (!pending) {
    pending = api.getCharacterAnimation(clip);
    animations.set(key, pending);
    pending.catch(() => animations.delete(key));
  }
  return pending;
}

export function forgetModels(): void {
  models.clear();
  animations.clear();
}

export type ViewerStatus = 'loading' | 'live' | 'failed';

export function useCharacterViewer({
  api,
  serverId,
  character,
  hostRef,
  enabled,
  width,
  height,
  still,
}: {
  api: ApiClient;
  serverId: string;
  character: Character3d;
  hostRef: RefObject<HTMLDivElement | null>;
  enabled: boolean;
  width: number;
  height: number;
  still: boolean;
}) {
  const [status, setStatus] = useState<ViewerStatus>('loading');
  const [clip, setClip] = useState<string | null>(null);
  const viewerRef = useRef<CharacterViewer | null>(null);
  const size = useRef({ width, height });
  size.current = { width, height };
  const apiRef = useRef(api);
  apiRef.current = api;

  useEffect(() => {
    const host = hostRef.current;
    if (!enabled || !host) return;
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let attempt = 0;
    setStatus('loading');

    const fail = () => {
      viewerRef.current?.dispose();
      viewerRef.current = null;
      if (!cancelled) setStatus('failed');
    };

    const start = async () => {
      let model: ArrayBuffer;
      let create: typeof import('./viewer/viewer').createViewer;
      try {
        [model, { createViewer: create }] = await Promise.all([
          fetchModel(apiRef.current, serverId, character),
          import('./viewer/viewer'),
        ]);
      } catch {
        if (cancelled) return;
        setStatus('failed');
        const wait = RETRY_SECONDS[Math.min(attempt, RETRY_SECONDS.length - 1)]!;
        attempt += 1;
        timer = setTimeout(() => void start(), wait * 1000);
        return;
      }
      if (cancelled) return;
      try {
        const viewer = create(host, {
          still,
          loadAnimation: (clipName) => fetchAnimation(apiRef.current, serverId, clipName),
          onLost: fail,
        });
        viewerRef.current = viewer;
        viewer.resize(size.current.width, size.current.height);
        await viewer.load(model);
        if (!cancelled && viewerRef.current === viewer) setStatus('live');
      } catch (error) {
        console.warn('3D character unavailable:', error);
        fail();
      }
    };
    void start();

    return () => {
      cancelled = true;
      clearTimeout(timer);
      viewerRef.current?.dispose();
      viewerRef.current = null;
      setClip(null);
    };
  }, [enabled, serverId, character, hostRef, still]);

  useEffect(() => {
    const viewer = viewerRef.current;
    if (!viewer || status !== 'live' || !width) return;
    viewer.resize(width, height);
    const measure = () => {
      const drawn = viewerRef.current?.readAlpha();
      if (drawn) setClip(silhouetteClip(drawn.width, drawn.height, drawn.alpha));
    };
    measure();
    // Once more when the pose and the hair have settled.
    const timer = setTimeout(measure, 900);
    return () => clearTimeout(timer);
  }, [status, width, height]);

  // Nothing is drawn while the page is hidden or the character is off screen.
  useEffect(() => {
    const host = hostRef.current;
    if (!host || status !== 'live') return;
    let onScreen = true;
    const update = () => viewerRef.current?.setActive(onScreen && !document.hidden);
    const observer =
      typeof IntersectionObserver === 'undefined'
        ? null
        : new IntersectionObserver((entries) => {
            onScreen = entries.some((entry) => entry.isIntersecting);
            update();
          });
    observer?.observe(host);
    document.addEventListener('visibilitychange', update);
    const follow = (event: PointerEvent) => viewerRef.current?.lookAt(event.clientX, event.clientY);
    window.addEventListener('pointermove', follow, { passive: true });
    update();
    return () => {
      observer?.disconnect();
      document.removeEventListener('visibilitychange', update);
      window.removeEventListener('pointermove', follow);
    };
  }, [status, hostRef]);

  return { status, clip, viewerRef };
}
