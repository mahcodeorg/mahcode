/**
 * Loads, caches, and plays `.vrma` animation clips on a mounted VRM model.
 * `@pixiv/three-vrm-animation` is dynamically imported on the first clip play
 * so it stays in its own lazy chunk until actually needed.
 */
import * as THREE from 'three';
import { GLTFLoader } from 'three/examples/jsm/loaders/GLTFLoader.js';
import type { VRM } from '@pixiv/three-vrm';
import type { VRMAnimation } from '@pixiv/three-vrm-animation';

/** Cross-fade duration when switching into a `.vrma` clip (seconds). */
const FADE_SECONDS = 0.25;

type VrmAnimationModule = typeof import('@pixiv/three-vrm-animation');

export interface AnimationPlayer {
  attach: (vrm: VRM) => void;
  play: (clip: string, loop?: boolean) => Promise<void>;
  stop: () => void;
  isPlaying: () => boolean;
  /** Advances the mixer when a clip is active; returns true if it drove the pose. */
  update: (dt: number) => boolean;
  dispose: () => void;
}

export function createAnimationPlayer(
  fetchClip?: (clip: string) => Promise<ArrayBuffer>,
): AnimationPlayer {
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
  let requestId = 0;

  const onFinished = (event: { action: THREE.AnimationAction }) => {
    if (event.action !== currentAction) return;
    currentAction = null;
    activeClip = null;
  };

  const clearAction = () => {
    if (currentAction) {
      currentAction.stop();
      currentAction = null;
    }
    activeClip = null;
  };

  const detach = () => {
    requestId += 1;
    clearAction();
    if (mixer) {
      mixer.removeEventListener('finished', onFinished);
      mixer.stopAllAction();
      if (currentVrm) mixer.uncacheRoot(currentVrm.scene);
      mixer = null;
    }
    currentVrm = null;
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

  return {
    attach(vrm) {
      detach();
      currentVrm = vrm;
      mixer = new THREE.AnimationMixer(vrm.scene);
      mixer.addEventListener('finished', onFinished);
    },

    async play(clip, loop = false) {
      if (!currentVrm || !mixer || !fetchClip) return;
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
          console.warn(`Failed to load VRMA clip "${clip}":`, err);
        }
        return;
      }
      if (reqId !== requestId || currentVrm !== targetVrm || mixer !== targetMixer) return;

      const animClip = mod.createVRMAnimationClip(vrmAnim, targetVrm);
      const nextAction = targetMixer.clipAction(animClip);
      const prevAction = currentAction;

      nextAction.reset();
      nextAction.clampWhenFinished = false;
      if (loop) {
        nextAction.setLoop(THREE.LoopRepeat, Infinity);
      } else {
        nextAction.setLoop(THREE.LoopOnce, 1);
      }

      if (prevAction && prevAction !== nextAction) {
        nextAction.play();
        prevAction.crossFadeTo(nextAction, FADE_SECONDS, false);
      } else {
        nextAction.fadeIn(FADE_SECONDS).play();
      }
      currentAction = nextAction;
      activeClip = clip;
    },

    stop() {
      requestId += 1;
      clearAction();
    },

    isPlaying() {
      return activeClip !== null && currentAction !== null;
    },

    update(dt) {
      if (!mixer || !currentAction) return false;
      mixer.update(dt);
      return currentAction !== null;
    },

    dispose() {
      detach();
    },
  };
}
