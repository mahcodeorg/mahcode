/**
 * Loads, caches, and plays `.vrma` animation clips on a mounted VRM model.
 * `@pixiv/three-vrm-animation` is dynamically imported on the first clip play
 * so it stays in its own lazy chunk until actually needed.
 */
import * as THREE from 'three';
import { GLTFLoader } from 'three/examples/jsm/loaders/GLTFLoader.js';
import type { VRM } from '@pixiv/three-vrm';
import type { VRMAnimation } from '@pixiv/three-vrm-animation';

/** Cross-fade duration for ambient/idle clip transitions (seconds). */
const IDLE_FADE_SECONDS = 0.85;
/** Cross-fade duration for explicit `avatar_animate` triggers (seconds). */
const TRIGGER_FADE_SECONDS = 0.45;
/** Ambient idle sequence cycled smoothly while mood is `'idle'`. */
const IDLE_SEQUENCE = ['look_around', 'thinking'] as const;
/** Default calm procedural rest window between ambient idle cycles (seconds). */
const DEFAULT_IDLE_REST_MIN_SECONDS = 10;
const DEFAULT_IDLE_REST_MAX_SECONDS = 30;

type VrmAnimationModule = typeof import('@pixiv/three-vrm-animation');
type PlaybackMode = 'none' | 'idle' | 'explicit';

export interface AnimationPlayerOptions {
  /** Random source in [0, 1) used for ambient rest intervals. */
  random?: () => number;
  /** Minimum rest duration between ambient idle cycles (seconds). */
  idleRestMinSeconds?: number;
  /** Maximum rest duration between ambient idle cycles (seconds). */
  idleRestMaxSeconds?: number;
}

export interface AnimationPlayer {
  attach: (vrm: VRM) => void;
  play: (clip: string, loop?: boolean) => Promise<void>;
  /** Enables or disables the paced ambient `look_around` → `thinking` → rest idle loop. */
  setIdleLoop: (enabled: boolean) => void;
  /** Smoothly fades out the currently playing clip over the given duration. */
  fadeOut: (duration?: number) => void;
  stop: () => void;
  isPlaying: () => boolean;
  /** Advances the mixer when a clip is active; returns true if it drove the pose. */
  update: (dt: number) => boolean;
  dispose: () => void;
}

export function createAnimationPlayer(
  fetchClip?: (clip: string) => Promise<ArrayBuffer>,
  onExplicitComplete?: () => void,
  options?: AnimationPlayerOptions,
): AnimationPlayer {
  const random = options?.random ?? Math.random;
  const restMin = Math.max(0, options?.idleRestMinSeconds ?? DEFAULT_IDLE_REST_MIN_SECONDS);
  const restMax = Math.max(restMin, options?.idleRestMaxSeconds ?? DEFAULT_IDLE_REST_MAX_SECONDS);
  const sampleRestSeconds = () => {
    const r = Math.min(Math.max(random(), 0), 1);
    return restMin + (restMax - restMin) * r;
  };

  let modPromise: Promise<VrmAnimationModule> | null = null;
  let loader: GLTFLoader | null = null;
  const cache = new Map<string, Promise<VRMAnimation>>();

  const loadModule = (): Promise<VrmAnimationModule> => {
    if (!modPromise) {
      modPromise = import('@pixiv/three-vrm-animation');
      modPromise.catch(() => {
        modPromise = null;
      });
    }
    return modPromise;
  };

  let currentVrm: VRM | null = null;
  let mixer: THREE.AnimationMixer | null = null;
  let currentAction: THREE.AnimationAction | null = null;
  let activeClip: string | null = null;
  let currentDuration = 0;
  let mode: PlaybackMode = 'none';
  let idleEnabled = false;
  let idleIndex = 0;
  let idleSwitching = false;
  let idleFailed = false;
  let idleRestRemaining = 0;
  let fadingOut = false;
  let fadeOutRemaining = 0;
  let requestId = 0;

  const clearAction = () => {
    if (currentAction) {
      currentAction.stop();
      currentAction = null;
    }
    activeClip = null;
    currentDuration = 0;
    fadingOut = false;
    fadeOutRemaining = 0;
  };

  const beginFadeOut = (duration: number) => {
    requestId += 1;
    idleSwitching = false;
    idleRestRemaining = 0;
    mode = 'none';
    if (!currentAction) return;
    if (fadingOut) return;
    currentAction.fadeOut(duration);
    fadingOut = true;
    fadeOutRemaining = duration;
  };

  const beginIdleRest = (fadeOutFirst: boolean) => {
    idleIndex = 0;
    idleSwitching = false;
    if (fadeOutFirst && currentAction) {
      requestId += 1;
      mode = 'none';
      if (!fadingOut) {
        currentAction.fadeOut(IDLE_FADE_SECONDS);
        fadingOut = true;
        fadeOutRemaining = IDLE_FADE_SECONDS;
      }
    }
    idleRestRemaining = sampleRestSeconds();
  };

  const loadClip = (clip: string, mod: VrmAnimationModule): Promise<VRMAnimation> => {
    const existing = cache.get(clip);
    if (existing) return existing;
    if (!fetchClip) {
      return Promise.reject(new Error('No VRMA animation loader configured'));
    }
    if (!loader) {
      loader = new GLTFLoader();
      loader.register((parser) => new mod.VRMAnimationLoaderPlugin(parser));
    }
    const gltfLoader = loader;
    const pending = fetchClip(clip).then(async (buffer) => {
      // The parser may keep views into the buffer, so it gets its own copy.
      const gltf = await gltfLoader.parseAsync(buffer.slice(0), '');
      const vrmAnim = (gltf.userData.vrmAnimations as VRMAnimation[] | undefined)?.[0];
      if (!vrmAnim) throw new Error(`No VRM animation found in clip "${clip}"`);
      return vrmAnim;
    });
    cache.set(clip, pending);
    pending.catch(() => cache.delete(clip));
    return pending;
  };

  const startClip = async (
    clip: string,
    opts: { loop: boolean; fade: number; nextMode: PlaybackMode; clampWhenFinished: boolean },
  ) => {
    if (!currentVrm || !mixer || !fetchClip) {
      if (opts.nextMode === 'idle') idleSwitching = false;
      return;
    }
    const reqId = ++requestId;
    const targetVrm = currentVrm;
    const targetMixer = mixer;
    let mod: VrmAnimationModule;
    let vrmAnim: VRMAnimation;
    try {
      mod = await loadModule();
      if (reqId !== requestId || currentVrm !== targetVrm || mixer !== targetMixer) return;
      vrmAnim = await loadClip(clip, mod);
    } catch (err) {
      if (reqId === requestId) {
        if (opts.nextMode === 'idle') {
          idleSwitching = false;
          idleFailed = true;
        }
        console.warn(`Failed to load VRMA clip "${clip}":`, err);
      }
      return;
    }
    if (reqId !== requestId || currentVrm !== targetVrm || mixer !== targetMixer) return;

    const animClip = mod.createVRMAnimationClip(vrmAnim, targetVrm);
    const nextAction = targetMixer.clipAction(animClip);
    const prevAction = currentAction;

    nextAction.reset();
    nextAction.clampWhenFinished = opts.clampWhenFinished;
    if (opts.loop) {
      nextAction.setLoop(THREE.LoopRepeat, Infinity);
    } else {
      nextAction.setLoop(THREE.LoopOnce, 1);
    }

    if (prevAction && prevAction !== nextAction) {
      nextAction.play();
      prevAction.crossFadeTo(nextAction, opts.fade, false);
    } else {
      nextAction.fadeIn(opts.fade).play();
    }

    currentAction = nextAction;
    activeClip = clip;
    currentDuration = animClip.duration;
    mode = opts.nextMode;
    idleSwitching = false;
    fadingOut = false;
    fadeOutRemaining = 0;
  };

  const triggerNextIdleClip = (advance: boolean) => {
    if (!idleEnabled || idleFailed || !currentVrm || !mixer || !fetchClip) return;
    if (advance) idleIndex = (idleIndex + 1) % IDLE_SEQUENCE.length;
    idleSwitching = true;
    const clip = IDLE_SEQUENCE[idleIndex]!;
    void startClip(clip, {
      loop: false,
      fade: IDLE_FADE_SECONDS,
      nextMode: 'idle',
      clampWhenFinished: true,
    });
  };

  const advanceIdle = () => {
    if (idleIndex < IDLE_SEQUENCE.length - 1) {
      triggerNextIdleClip(true);
    } else {
      beginIdleRest(true);
    }
  };

  const onFinished = (event: { action: THREE.AnimationAction }) => {
    if (event.action !== currentAction || fadingOut) return;
    if (mode === 'idle' && idleEnabled) {
      if (!idleSwitching) advanceIdle();
      return;
    }
    const wasExplicit = mode === 'explicit';
    clearAction();
    mode = 'none';
    if (wasExplicit) {
      onExplicitComplete?.();
      if (idleEnabled && !idleFailed) {
        beginIdleRest(false);
      }
    }
  };

  const detach = () => {
    requestId += 1;
    clearAction();
    mode = 'none';
    idleSwitching = false;
    idleRestRemaining = 0;
    idleIndex = 0;
    if (mixer) {
      mixer.removeEventListener('finished', onFinished);
      mixer.stopAllAction();
      if (currentVrm) mixer.uncacheRoot(currentVrm.scene);
      mixer = null;
    }
    currentVrm = null;
  };

  return {
    attach(vrm) {
      detach();
      idleFailed = false;
      currentVrm = vrm;
      mixer = new THREE.AnimationMixer(vrm.scene);
      mixer.addEventListener('finished', onFinished);
      if (idleEnabled) triggerNextIdleClip(false);
    },

    play(clip, loop = false) {
      if (!currentVrm || !mixer || !fetchClip) return Promise.resolve();
      idleSwitching = false;
      idleRestRemaining = 0;
      return startClip(clip, {
        loop,
        fade: TRIGGER_FADE_SECONDS,
        nextMode: 'explicit',
        clampWhenFinished: false,
      });
    },

    setIdleLoop(enabled) {
      if (enabled === idleEnabled) return;
      idleEnabled = enabled;
      if (enabled) {
        idleFailed = false;
        if (mode === 'none' && !idleSwitching) {
          idleRestRemaining = 0;
          idleIndex = 0;
          triggerNextIdleClip(false);
        }
      } else {
        idleRestRemaining = 0;
        if (mode === 'idle') {
          beginFadeOut(IDLE_FADE_SECONDS);
        }
      }
    },

    fadeOut(duration = IDLE_FADE_SECONDS) {
      beginFadeOut(duration);
    },

    stop() {
      beginFadeOut(TRIGGER_FADE_SECONDS);
    },

    isPlaying() {
      return activeClip !== null && currentAction !== null;
    },

    update(dt) {
      if (!mixer) return false;
      if (!currentAction) {
        if (idleEnabled && !idleFailed && mode === 'none' && !idleSwitching) {
          if (idleRestRemaining > 0) {
            idleRestRemaining = Math.max(0, idleRestRemaining - dt);
            if (idleRestRemaining === 0) {
              idleIndex = 0;
              triggerNextIdleClip(false);
            }
          } else {
            triggerNextIdleClip(false);
          }
        }
        return false;
      }

      mixer.update(dt);

      if (fadingOut) {
        fadeOutRemaining -= dt;
        if (fadeOutRemaining <= 0) {
          clearAction();
          return false;
        }
        return true;
      }

      // Cross-fade smoothly before the clip reaches its final frame so there is no snap.
      if (mode === 'idle' && idleEnabled && !idleSwitching && currentDuration > 0) {
        const fadeLead = Math.min(IDLE_FADE_SECONDS, Math.max(0.15, currentDuration * 0.4));
        const remaining = currentDuration - currentAction.time;
        if (remaining <= fadeLead) {
          advanceIdle();
        }
      }

      return currentAction !== null;
    },

    dispose() {
      detach();
    },
  };
}
