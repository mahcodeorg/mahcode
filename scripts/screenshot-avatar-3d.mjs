#!/usr/bin/env node
// Renders the small picture of a 3D character from its real model: a strip of
// six 256×256 head-and-shoulders frames on the 2D avatars' background, in their
// order (idle, blink, thinking, happy, question, sleepy).
//
//   node scripts/screenshot-avatar-3d.mjs <id> [--head=1.0] [--drop=0]
//
// Needs Chrome or Chromium (or CHROME=/path) and `npm ci` in frontend/.
// --head scales the framing (above 1 shows more), --drop moves the view down.
import { spawn } from 'node:child_process';
import { createReadStream, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync, mkdirSync } from 'node:fs';
import { createServer } from 'node:http';
import { dirname, join, normalize, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);
const id = args.find((a) => !a.startsWith('--'));
const option = (name, fallback) => Number(args.find((a) => a.startsWith(`--${name}=`))?.split('=')[1] ?? fallback);
const catalog = JSON.parse(readFileSync(join(root, 'assets/avatars-3d/catalog.json'), 'utf8'));
const model = catalog.models.find((m) => m.id === id);
if (!model) {
  console.error(`usage: screenshot-avatar-3d.mjs <id>   (catalog: ${catalog.models.map((m) => m.id).join(', ')})`);
  process.exit(1);
}
const out = join(root, 'frontend/src/assets/avatars-3d', `${id}.webp`);
const chrome =
  process.env.CHROME ??
  ['/usr/bin/google-chrome-stable', '/usr/bin/google-chrome', '/usr/bin/chromium',
    '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'].find(existsSync);
if (!chrome) {
  console.error('no Chrome found; set CHROME=/path/to/chrome');
  process.exit(1);
}

const PAGE = `<!doctype html><meta charset="utf-8">
<script type="importmap">{"imports":{
"three":"/frontend/node_modules/three/build/three.module.js",
"three/examples/jsm/":"/frontend/node_modules/three/examples/jsm/",
"@pixiv/three-vrm":"/frontend/node_modules/@pixiv/three-vrm/lib/three-vrm.module.js"}}</script>
<script type="module">
import * as THREE from 'three';
import { GLTFLoader } from 'three/examples/jsm/loaders/GLTFLoader.js';
import { MeshoptDecoder } from 'three/examples/jsm/libs/meshopt_decoder.module.js';
import { VRMLoaderPlugin, VRMUtils } from '@pixiv/three-vrm';
try {
  const SIZE = 256, SUPER = 3;
  const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
  renderer.setSize(SIZE * SUPER, SIZE * SUPER);
  const scene = new THREE.Scene();
  const key = new THREE.DirectionalLight(0xfff6ee, 2.1); key.position.set(0.8, 1.6, 2.2);
  const rim = new THREE.DirectionalLight(0x8fd8ff, 1.3); rim.position.set(-1.6, 1.4, -1.6);
  scene.add(key, rim, new THREE.AmbientLight(0xeef2ff, 1.1));
  const loader = new GLTFLoader();
  loader.setMeshoptDecoder(MeshoptDecoder);
  loader.register((p) => new VRMLoaderPlugin(p));
  const vrm = (await loader.loadAsync('/assets/avatars-3d/${model.file}')).userData.vrm;
  VRMUtils.rotateVRM0(vrm);
  scene.add(vrm.scene);
  const flip = vrm.meta?.metaVersion === '0' ? -1 : 1;
  const bone = (name, x, y, z) => vrm.humanoid.getNormalizedBoneNode(name)?.rotation.set(x * flip, y, z * flip);
  bone('leftUpperArm', 0, 0, -1.1); bone('rightUpperArm', 0, 0, 1.1);
  vrm.update(0);
  vrm.scene.updateMatrixWorld(true);
  const head = vrm.humanoid.getRawBoneNode('head').getWorldPosition(new THREE.Vector3());
  const top = new THREE.Box3().setFromObject(vrm.scene).max.y;
  // Head and shoulders: from just above the hair to the upper chest.
  const span = (top - head.y) * ${1.85 * option('head', 1)};
  const camera = new THREE.PerspectiveCamera(16, 1, 0.1, 20);
  const distance = span / (2 * Math.tan(THREE.MathUtils.degToRad(8)));
  const centre = top + span * ${0.04} - span / 2 - ${option('drop', 0)};
  camera.position.set(0, centre, distance);
  camera.lookAt(0, centre, 0);
  // [faces, head angles]
  const frames = [
    [{ relaxed: 0.45 }, [0, 0, 0.05]],
    [{ blink: 1, relaxed: 0.45 }, [0, 0, 0.05]],
    [{ ou: 0.35, lookUp: 1 }, [-0.1, 0.14, 0.16]],
    [{ happy: 1 }, [-0.04, 0, -0.09]],
    [{ surprised: 0.6, Surprised: 0.6, oh: 0.35 }, [0, -0.06, 0.2]],
    [{ blink: 0.9, relaxed: 0.5 }, [0.2, 0.03, 0.13]],
  ];
  const strip = document.createElement('canvas');
  strip.width = SIZE * frames.length; strip.height = SIZE;
  const paint = strip.getContext('2d');
  paint.fillStyle = '#12141a';
  paint.fillRect(0, 0, strip.width, strip.height);
  paint.imageSmoothingQuality = 'high';
  frames.forEach(([faces, angles], i) => {
    vrm.expressionManager.resetValues();
    for (const [name, value] of Object.entries(faces)) vrm.expressionManager.setValue(name, value);
    bone('head', ...angles);
    if (faces.lookUp) { bone('leftEye', -0.14, 0.14, 0); bone('rightEye', -0.14, 0.14, 0); }
    else { bone('leftEye', 0, 0, 0); bone('rightEye', 0, 0, 0); }
    for (let n = 0; n < 40; n += 1) vrm.update(1 / 30);
    renderer.render(scene, camera);
    paint.drawImage(renderer.domElement, i * SIZE, 0, SIZE, SIZE);
  });
  const blob = await new Promise((done) => strip.toBlob(done, 'image/webp', 0.84));
  await fetch('/result', { method: 'POST', body: blob });
} catch (error) {
  await fetch('/failed', { method: 'POST', body: String(error.stack ?? error) });
}
</script>`;

const TYPES = { '.js': 'text/javascript', '.vrm': 'model/gltf-binary' };
let finish;
const done = new Promise((r) => (finish = r));
const server = createServer((request, response) => {
  if (request.method === 'POST') {
    const chunks = [];
    request.on('data', (c) => chunks.push(c));
    request.on('end', () => {
      response.end();
      finish({ ok: request.url === '/result', body: Buffer.concat(chunks) });
    });
    return;
  }
  if (request.url === '/') return response.setHeader('content-type', 'text/html').end(PAGE);
  const file = normalize(join(root, decodeURIComponent(request.url.split('?')[0])));
  if (!file.startsWith(root + sep) || !existsSync(file)) return response.writeHead(404).end();
  response.setHeader('content-type', TYPES[file.slice(file.lastIndexOf('.'))] ?? 'application/octet-stream');
  createReadStream(file).pipe(response);
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
mkdirSync(join(root, '.tmp'), { recursive: true });
const profile = mkdtempSync(join(root, '.tmp', 'chrome-'));
const browser = spawn(chrome, [
  '--headless=new', '--no-first-run', '--use-angle=swiftshader', '--enable-unsafe-swiftshader',
  `--user-data-dir=${profile}`, `http://127.0.0.1:${server.address().port}/`,
], { stdio: 'ignore' });
const timeout = setTimeout(() => finish({ ok: false, body: Buffer.from('timed out') }), 120_000);
const result = await done;
clearTimeout(timeout);
browser.kill();
await new Promise((r) => browser.once('exit', r));
server.close();
rmSync(profile, { recursive: true, force: true });
if (!result.ok) {
  console.error(result.body.toString());
  process.exit(1);
}
mkdirSync(dirname(out), { recursive: true });
writeFileSync(out, result.body);
console.log(`${out} (${result.body.length} bytes)`);
