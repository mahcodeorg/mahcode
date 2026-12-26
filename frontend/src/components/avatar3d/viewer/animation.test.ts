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

  it('cycles look_around -> thinking -> fades out -> rests 10-30s -> resumes look_around', async () => {
    const fetchClip = makeFetch();
    const random = vi.fn(() => 0.5); // 10 + (30 - 10) * 0.5 = 20s rest
    const player = createAnimationPlayer(fetchClip, undefined, { random });
    player.attach(makeVrm());

    player.setIdleLoop(true);
    await vi.waitFor(() => expect(player.isPlaying()).toBe(true));
    expect(fetchClip).toHaveBeenCalledTimes(1);
    expect(fetchClip).toHaveBeenLastCalledWith('look_around');

    // Mock clips are 2s long; fadeLead is min(0.85, max(0.15, 0.8)) = 0.8s, so trigger at 1.2s.
    expect(player.update(1.3)).toBe(true);
    await vi.waitFor(() => expect(fetchClip).toHaveBeenCalledTimes(2));
    expect(fetchClip).toHaveBeenLastCalledWith('thinking');

    // Advance thinking to fade lead so it begins fading out over 0.85s into rest.
    expect(player.update(1.3)).toBe(true);
    expect(random).toHaveBeenCalledTimes(1);
    // Still fading out before 0.85s elapses.
    expect(player.update(0.4)).toBe(true);
    // Fade-out completes and hands back to procedural idle pose.
    expect(player.update(0.5)).toBe(false);
    expect(player.isPlaying()).toBe(false);
    expect(fetchClip).toHaveBeenCalledTimes(2);

    // Rests calmly for the sampled 20s window without triggering look_around.
    expect(player.update(19.5)).toBe(false);
    expect(player.isPlaying()).toBe(false);
    expect(fetchClip).toHaveBeenCalledTimes(2);

    // Reaching 20s total rest triggers a fresh look_around clip (cached, so no new fetch).
    expect(player.update(0.5)).toBe(false);
    await vi.waitFor(() => expect(player.isPlaying()).toBe(true));
    // Re-uses cache, so fetch count stays 2.
    expect(fetchClip).toHaveBeenCalledTimes(2);

    player.dispose();
  });

  it('cancels a pending rest timer when setIdleLoop(false) is called', async () => {
    const fetchClip = makeFetch();
    const random = vi.fn(() => 0); // 10s rest
    const player = createAnimationPlayer(fetchClip, undefined, { random });
    player.attach(makeVrm());

    player.setIdleLoop(true);
    await vi.waitFor(() => expect(player.isPlaying()).toBe(true));
    player.update(1.3); // look_around -> thinking
    await vi.waitFor(() => expect(fetchClip).toHaveBeenLastCalledWith('thinking'));
    player.update(1.3); // thinking -> fade out
    expect(player.update(0.9)).toBe(false); // now resting for 10s

    // Leaving idle cancels the rest timer.
    player.setIdleLoop(false);
    expect(player.update(20)).toBe(false);
    expect(player.isPlaying()).toBe(false);

    player.dispose();
  });

  it('resets to a fresh 10-30s rest after an explicit play() finishes while idle', async () => {
    const fetchClip = makeFetch();
    const onExplicitComplete = vi.fn();
    const random = vi.fn(() => 1); // 30s rest
    const player = createAnimationPlayer(fetchClip, onExplicitComplete, { random });
    player.attach(makeVrm());

    player.setIdleLoop(true);
    await vi.waitFor(() => expect(player.isPlaying()).toBe(true));

    await player.play('wave', false);
    expect(player.isPlaying()).toBe(true);

    // Explicit clip plays cleanly to full completion (2s) without being cut off at fadeLead.
    expect(player.update(1.5)).toBe(true);
    expect(onExplicitComplete).not.toHaveBeenCalled();

    expect(player.update(0.6)).toBe(false);
    expect(onExplicitComplete).toHaveBeenCalledTimes(1);
    expect(player.isPlaying()).toBe(false);
    expect(random).toHaveBeenCalledTimes(1);

    // Does not immediately fidget right after the explicit clip.
    expect(player.update(29.5)).toBe(false);
    expect(player.isPlaying()).toBe(false);

    // Resumes look_around once the full 30s rest completes.
    expect(player.update(0.5)).toBe(false);
    await vi.waitFor(() => expect(player.isPlaying()).toBe(true));

    player.dispose();
  });
});
