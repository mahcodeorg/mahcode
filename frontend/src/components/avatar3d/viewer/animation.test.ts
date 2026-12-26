import { describe, expect, it, vi } from 'vitest';
import * as THREE from 'three';
import type { VRM } from '@pixiv/three-vrm';

vi.mock('@pixiv/three-vrm-animation', () => ({
  VRMAnimationLoaderPlugin: class {},
  createVRMAnimationClip: (anim: { name?: string; duration?: number }) =>
    new THREE.AnimationClip(anim.name ?? 'clip', anim.duration ?? 2, []),
}));

vi.mock('three/examples/jsm/loaders/GLTFLoader.js', () => ({
  GLTFLoader: class {
    register() {
      return this;
    }
    async parseAsync(buffer: ArrayBuffer) {
      const name = new TextDecoder().decode(buffer);
      return { userData: { vrmAnimations: [{ name, duration: 2 }] } };
    }
  },
}));

import { createAnimationPlayer } from './animation';

function makeVrm(): VRM {
  return { scene: new THREE.Object3D() } as unknown as VRM;
}

function makeFetch() {
  return vi.fn(async (clip: string) => new TextEncoder().encode(clip).buffer);
}

describe('createAnimationPlayer', () => {
  it('fades out an ambient idle loop when disabled', async () => {
    const fetchClip = makeFetch();
    const onExplicitComplete = vi.fn();
    const player = createAnimationPlayer(fetchClip, onExplicitComplete);
    player.attach(makeVrm());

    player.setIdleLoop(true);
    await vi.waitFor(() => expect(player.isPlaying()).toBe(true));

    player.setIdleLoop(false);
    // Still fading out before the fade duration elapses.
    expect(player.update(0.2)).toBe(true);
    // Completes fade-out after 0.85s total.
    expect(player.update(0.7)).toBe(false);
    expect(player.isPlaying()).toBe(false);
    expect(onExplicitComplete).not.toHaveBeenCalled();

    player.dispose();
  });

  it('does not cut off an explicit play() clip when the idle loop changes', async () => {
    const fetchClip = makeFetch();
    const onExplicitComplete = vi.fn();
    const player = createAnimationPlayer(fetchClip, onExplicitComplete);
    player.attach(makeVrm());

    await player.play('jump', false);
    expect(player.isPlaying()).toBe(true);

    // Mood flipping between idle/thinking/happy toggles setIdleLoop without fading out explicit clips.
    player.setIdleLoop(false);
    expect(player.update(1.0)).toBe(true);
    expect(player.isPlaying()).toBe(true);
    expect(onExplicitComplete).not.toHaveBeenCalled();

    // Once the explicit clip finishes naturally, it hands control back and notifies completion.
    expect(player.update(1.1)).toBe(false);
    expect(player.isPlaying()).toBe(false);
    expect(onExplicitComplete).toHaveBeenCalledTimes(1);

    player.dispose();
  });

  it('does not cut off an explicit play() clip started while idle loop is enabled', async () => {
    const fetchClip = makeFetch();
    const onExplicitComplete = vi.fn();
    const player = createAnimationPlayer(fetchClip, onExplicitComplete);
    player.attach(makeVrm());

    player.setIdleLoop(true);
    await vi.waitFor(() => expect(player.isPlaying()).toBe(true));

    await player.play('jump', false);
    expect(player.isPlaying()).toBe(true);

    // Leaving idle (e.g. mood -> thinking/happy) must not cancel or fade out the explicit jump clip.
    player.setIdleLoop(false);
    expect(player.update(1.0)).toBe(true);
    expect(player.isPlaying()).toBe(true);
    expect(onExplicitComplete).not.toHaveBeenCalled();

    expect(player.update(1.1)).toBe(false);
    expect(player.isPlaying()).toBe(false);
    expect(onExplicitComplete).toHaveBeenCalledTimes(1);

    player.dispose();
  });
});
