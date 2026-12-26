/**
 * Draws one VRM character on a transparent canvas. Loaded only when a 3D
 * character is actually shown: this module pulls in three.js.
 */
import * as THREE from 'three';
import { GLTFLoader } from 'three/examples/jsm/loaders/GLTFLoader.js';
import { MeshoptDecoder } from 'three/examples/jsm/libs/meshopt_decoder.module.js';
import { VRM, VRMLoaderPlugin, VRMUtils } from '@pixiv/three-vrm';
import type { BotAvatarMood } from '../../bots/botAnimatedAvatars';
import { createAnimationPlayer } from './animation';
import { FACES, POSED_BONES, poseAt, type MotionInput } from './motion';

export interface ViewerOptions {
  still: boolean;
  /** Fetches binary `.vrma` clip bytes by canonical snake_case clip id. */
  loadAnimation?: (clip: string) => Promise<ArrayBuffer>;
  /** The graphics context was taken away; show the picture instead. */
  onLost: () => void;
}

export interface CharacterViewer {
  load: (model: ArrayBuffer) => Promise<void>;
  setMood: (mood: BotAvatarMood) => void;
  setTalking: (talking: boolean) => void;
  setHeld: (held: boolean) => void;
  playAnimation: (clip: string, loop?: boolean) => Promise<void>;
  stopAnimation: () => void;
  click: () => void;
  /** The pointer in page coordinates, so the head can follow it. */
  lookAt: (x: number, y: number) => void;
  resize: (width: number, height: number) => void;
  /** False stops drawing (hidden page, scrolled away). */
  setActive: (active: boolean) => void;
  /** Draws now and returns the alpha of each pixel, y = 0 at the top. */
  readAlpha: () => { width: number; height: number; alpha: (x: number, y: number) => number } | null;
  dispose: () => void;
}

/** Frames per second: idle, while something happens, and when held still. */
const FPS_IDLE = 24;
const FPS_LIVELY = 30;
const FPS_STILL = 8;
/** Head height as a part of the box, from the top. */
const HEAD_AT = 0.22;

export function createViewer(host: HTMLElement, options: ViewerOptions): CharacterViewer {
  // Throws when WebGL is missing; the caller falls back to the picture.
  const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, powerPreference: 'low-power' });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
  renderer.setClearColor(0x000000, 0);
  const canvas = renderer.domElement;
  canvas.style.cssText = 'display:block;width:100%;height:100%;pointer-events:none';
  host.appendChild(canvas);

  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(18, 2 / 3, 0.1, 40);
  const key = new THREE.DirectionalLight(0xfff6ee, 2.1);
  key.position.set(0.8, 1.6, 2.2);
  const rim = new THREE.DirectionalLight(0x8fd8ff, 0.8);
  rim.position.set(-1.6, 1.4, -1.6);
  scene.add(key, rim, new THREE.AmbientLight(0xeef2ff, 1.1));
  const shadow = new THREE.Mesh(
    new THREE.CircleGeometry(0.26, 32),
    new THREE.MeshBasicMaterial({ color: 0x000000, transparent: true, opacity: 0.16, depthWrite: false }),
  );
  shadow.rotation.x = -Math.PI / 2;
  scene.add(shadow);

  const gaze = new THREE.Object3D();
  scene.add(gaze);
  const animation = createAnimationPlayer(options.loadAnimation);

  let vrm: VRM | null = null;
  let modelHeight = 1.6;
  let disposed = false;
  let active = true;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let previous = performance.now();
  const started = previous;
  let mood: BotAvatarMood = 'idle';
  let moodSince = 0;
  let talking = false;
  let held = false;
  let droppedAt = -100;
  let clickedAt = -100;
  const look = { x: 0, y: 0 };
  const now = () => (performance.now() - started) / 1000;

  const frame = () => {
    // Show the whole figure with a little air above the head and under the feet.
    const span = modelHeight * 1.1;
    const distance = span / (2 * Math.tan(THREE.MathUtils.degToRad(camera.fov / 2)));
    const centre = modelHeight * 0.515;
    camera.position.set(0, centre, distance);
    camera.lookAt(0, centre, 0);
  };

  const step = (dt: number, blend: number) => {
    if (!vrm) return;
    if (animation.update(dt)) {
      vrm.update(dt);
      return;
    }
    const t = now();
    const input: MotionInput = {
      time: t,
      mood,
      moodAge: t - moodSince,
      talking,
      held,
      sinceDrop: t - droppedAt,
      sinceClick: t - clickedAt,
      lookX: look.x,
      lookY: look.y,
      still: options.still,
    };
    const pose = poseAt(input);
    const flip = vrm.meta?.metaVersion === '0' ? -1 : 1;
    for (const name of POSED_BONES) {
      const node = vrm.humanoid.getNormalizedBoneNode(name);
      const target = pose.bones[name];
      if (!node || !target) continue;
      node.rotation.x += (target[0] * flip - node.rotation.x) * blend;
      node.rotation.y += (target[1] - node.rotation.y) * blend;
      node.rotation.z += (target[2] * flip - node.rotation.z) * blend;
    }
    const faces = vrm.expressionManager;
    if (faces) {
      for (const name of FACES) {
        const target = pose.faces[name] ?? 0;
        // Blinks and mouth shapes are quick; the rest of the face eases.
        const quick = name === 'blink' || name.length === 2;
        const value = faces.getValue(name) ?? 0;
        faces.setValue(name, quick ? target : value + (target - value) * blend);
      }
      // VRM 0.x names its own shapes with a capital.
      faces.setValue('Surprised', faces.getValue('surprised') ?? pose.faces.surprised ?? 0);
    }
    vrm.scene.position.y += (pose.lift - vrm.scene.position.y) * Math.min(1, blend * 1.5);
    const eyes = options.still ? 0 : 1;
    gaze.position.set(
      (mood === 'thinking' ? 0.6 : look.x * 0.8) * eyes,
      modelHeight * 0.86 + (mood === 'thinking' ? 0.45 : look.y * 0.4) * eyes,
      2,
    );
    vrm.update(dt);
  };

  const draw = () => renderer.render(scene, camera);

  const stop = () => {
    if (timer !== null) clearTimeout(timer);
    timer = null;
  };

  const tick = () => {
    timer = null;
    if (disposed || !active || !vrm) return;
    const time = performance.now();
    const dt = Math.min((time - previous) / 1000, 0.1);
    previous = time;
    step(dt, 1 - Math.exp(-dt * 8));
    draw();
    const t = now();
    const lively =
      animation.isPlaying() || held || talking || t - droppedAt < 1.5 || t - clickedAt < 1.8 || t - moodSince < 3;
    const fps = lively ? FPS_LIVELY : options.still ? FPS_STILL : FPS_IDLE;
    timer = setTimeout(() => requestAnimationFrame(tick), Math.max(0, 1000 / fps - 12));
  };

  const run = () => {
    if (disposed || !active || !vrm || timer !== null) return;
    previous = performance.now();
    timer = setTimeout(tick, 0);
  };

  const onLost = (event: Event) => {
    event.preventDefault();
    stop();
    options.onLost();
  };
  canvas.addEventListener('webglcontextlost', onLost);

  return {
    async load(model) {
      const loader = new GLTFLoader();
      loader.setMeshoptDecoder(MeshoptDecoder);
      loader.register((parser) => new VRMLoaderPlugin(parser));
      // The parser may keep views into the buffer, so it gets its own copy.
      const gltf = await loader.parseAsync(model.slice(0), '');
      const loaded = gltf.userData.vrm as VRM | undefined;
      if (!loaded) throw new Error('not a VRM model');
      if (disposed) {
        VRMUtils.deepDispose(loaded.scene);
        return;
      }
      if (vrm) {
        animation.dispose();
        scene.remove(vrm.scene);
        VRMUtils.deepDispose(vrm.scene);
      }
      VRMUtils.rotateVRM0(loaded);
      loaded.scene.traverse((object) => {
        object.frustumCulled = false;
      });
      const box = new THREE.Box3().setFromObject(loaded.scene);
      modelHeight = Math.max(0.5, box.max.y);
      scene.add(loaded.scene);
      if (loaded.lookAt) loaded.lookAt.target = gaze;
      vrm = loaded;
      animation.attach(loaded);
      frame();
      // Stand in the pose at once: never a frame of the T pose, and settle the hair.
      step(0, 1);
      loaded.springBoneManager?.setInitState();
      for (let i = 0; i < 20; i += 1) loaded.update(1 / 30);
      draw();
      animation.setIdleLoop(mood === 'idle' && !options.still);
      run();
    },
    setMood(next) {
      if (next === mood) return;
      mood = next;
      moodSince = now();
      const shouldIdle = next === 'idle' && !options.still;
      animation.setIdleLoop(shouldIdle);
      if (!shouldIdle && animation.isPlaying()) {
        animation.fadeOut();
      }
      if (!disposed && active && vrm) run();
    },
    setTalking(next) {
      talking = next;
    },
    setHeld(next) {
      if (held && !next) droppedAt = now();
      held = next;
    },
    playAnimation(clip, loop = false) {
      if (disposed || !vrm) return Promise.resolve();
      return animation.play(clip, loop).then(() => {
        if (!disposed && active && vrm) run();
      });
    },
    stopAnimation() {
      animation.stop();
    },
    click() {
      clickedAt = now();
    },
    lookAt(x, y) {
      const rect = host.getBoundingClientRect();
      look.x = THREE.MathUtils.clamp((x - (rect.left + rect.width / 2)) / 500, -1, 1);
      look.y = THREE.MathUtils.clamp((rect.top + rect.height * HEAD_AT - y) / 400, -1, 1);
    },
    resize(width, height) {
      renderer.setSize(width, height, false);
      camera.aspect = width / height;
      camera.updateProjectionMatrix();
      if (vrm) draw();
    },
    setActive(next) {
      active = next;
      if (next) run();
      else stop();
    },
    readAlpha() {
      if (!vrm) return null;
      draw();
      const gl = renderer.getContext();
      const width = gl.drawingBufferWidth;
      const height = gl.drawingBufferHeight;
      const pixels = new Uint8Array(width * height * 4);
      gl.readPixels(0, 0, width, height, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
      return { width, height, alpha: (x, y) => pixels[((height - 1 - y) * width + x) * 4 + 3] ?? 0 };
    },
    dispose() {
      if (disposed) return;
      disposed = true;
      stop();
      canvas.removeEventListener('webglcontextlost', onLost);
      animation.dispose();
      if (vrm) VRMUtils.deepDispose(vrm.scene);
      vrm = null;
      shadow.geometry.dispose();
      (shadow.material as THREE.Material).dispose();
      renderer.dispose();
      renderer.forceContextLoss();
      canvas.remove();
    },
  };
}
