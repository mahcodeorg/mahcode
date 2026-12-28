#!/usr/bin/env node
// Measures transcript scroll smoothness in headless Chrome while older history
// loads. Not part of CI. Needs `npm ci` in frontend/,
// Chrome and sway (headless, nothing appears on screen).
//
//   scripts/measure-transcript-scroll.mjs [filter]     e.g. "desktop fast 200"
//   SHOTS=.tmp/shots takes screenshots of the layout with the 3D character instead.
//   ENGINE=webkit measures wheel scrolling in WebKitGTK instead.
//   CHROME=/path/to/chrome overrides the browser.
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { extname, join, relative, resolve } from 'node:path';

const repo = resolve(import.meta.dirname, '..');
const work = join(repo, '.tmp', 'scroll-harness');
const dist = join(work, 'dist');
const profile = join(work, 'profile');
mkdirSync(work, { recursive: true });
execFileSync('npx', ['vite', 'build', '--config', 'harness/scroll/vite.config.ts', '--logLevel', 'warn'], {
  cwd: join(repo, 'frontend'),
  env: { ...process.env, HARNESS_OUT: dist },
  stdio: 'inherit',
});

const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.woff2': 'font/woff2' };
const server = createServer((req, res) => {
  const path = new URL(req.url, 'http://x').pathname;
  const image = /^\/img\/(\d+)\.svg$/.exec(path);
  if (image) {
    const height = 90 + (Number(image[1]) % 5) * 60;
    setTimeout(() => {
      res.writeHead(200, { 'content-type': 'image/svg+xml' });
      res.end(`<svg xmlns="http://www.w3.org/2000/svg" width="420" height="${height}"><rect width="100%" height="100%" fill="#678"/></svg>`);
    }, 80);
    return;
  }
  const asset = /^\/avatars\/(models\/\w+\.vrm|vrma\/\w+\.vrma)$/.exec(path);
  if (asset) {
    const source = join(repo, 'assets', 'avatars-3d', asset[1]);
    return existsSync(source) ? res.writeHead(200).end(readFileSync(source)) : res.writeHead(404).end();
  }
  const file = join(dist, path === '/' ? 'index.html' : path);
  if (!file.startsWith(dist) || !existsSync(file)) return res.writeHead(404).end();
  res.writeHead(200, { 'content-type': TYPES[extname(file)] ?? 'application/octet-stream' });
  res.end(readFileSync(file));
});
await new Promise((done) => server.listen(0, '127.0.0.1', done));
const origin = `http://127.0.0.1:${server.address().port}`;

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
rmSync(profile, { recursive: true, force: true });

// A private compositor with no screen, so Chrome scrolls with real frame pacing.
// The socket directory goes through /proc/self/cwd to stay under the length limit.
const runtime = join(work, 'rt');
rmSync(runtime, { recursive: true, force: true });
mkdirSync(runtime, { recursive: true, mode: 0o700 });
writeFileSync(join(work, 'sway.conf'), 'xwayland disable\noutput HEADLESS-1 resolution 1800x1200@60Hz\ndefault_border none\n');
const env = {
  ...process.env,
  XDG_RUNTIME_DIR: `/proc/self/cwd/${relative(repo, runtime)}`,
  WAYLAND_DISPLAY: 'wayland-1',
  WLR_BACKENDS: 'headless',
  WLR_LIBINPUT_NO_DEVICES: '1',
};
for (const name of ['DISPLAY', 'HYPRLAND_INSTANCE_SIGNATURE', 'SWAYSOCK', 'DBUS_SESSION_BUS_ADDRESS']) delete env[name];
const { WAYLAND_DISPLAY: _, ...swayEnv } = env;
const sway = spawn('sway', ['-c', join(work, 'sway.conf')], { cwd: repo, env: swayEnv, stdio: 'ignore' });
// An interrupted run must not leave a compositor or a browser behind.
let chrome = null;
for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP']) {
  process.on(signal, () => {
    chrome?.kill();
    sway.kill();
    process.exit(1);
  });
}
for (let i = 0; i < 100 && !existsSync(join(runtime, 'wayland-1')); i++) await sleep(100);
if (process.env.ENGINE === 'webkit') {
  const words = process.argv.slice(2).join(' ').split(' ').filter(Boolean);
  const scenarios = ['slow', 'fast']
    .flatMap((input) => [50, 200, 500].flatMap((delay) => ['', 'avatar', 'avatar-stream'].map((v) => [input, delay, v])))
    .filter((s) => words.every((w) => [s[0], String(s[1]), s[2] || 'plain'].includes(w)));
  const driver = spawn('python3', ['-I', join(repo, 'scripts', 'measure-transcript-scroll-webkit.py'), origin, JSON.stringify(scenarios)], {
    cwd: repo,
    env: { ...env, GDK_BACKEND: 'wayland' },
    stdio: ['ignore', 'pipe', 'inherit'],
  });
  let out = '';
  driver.stdout.on('data', (data) => (out += data));
  await new Promise((done) => driver.on('close', done));
  const [engine, ...results] = out.trim().split('\n').map((line) => JSON.parse(line));
  console.log(engine?.engine);
  console.table(Object.fromEntries(results.map(({ name, ...row }) => [name, row])));
  sway.kill();
  server.close();
  process.exit(driver.exitCode ?? 1);
}
chrome = spawn(
  process.env.CHROME ?? '/opt/google/chrome/chrome',
  ['--ozone-platform=wayland', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--enable-smooth-scrolling', '--no-first-run', '--password-store=basic', '--disable-extensions', '--disable-component-extensions-with-background-pages', 'about:blank'],
  { cwd: repo, env, stdio: 'ignore' },
);

async function connect() {
  const portFile = join(profile, 'DevToolsActivePort');
  for (let i = 0; i < 100 && !existsSync(portFile); i++) await sleep(100);
  await sleep(200);
  const port = readFileSync(portFile, 'utf8').split('\n')[0];
  const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  const ws = new WebSocket(targets.find((t) => t.type === 'page').webSocketDebuggerUrl);
  await new Promise((done) => (ws.onopen = done));
  const pending = new Map();
  let id = 0;
  ws.onmessage = ({ data }) => {
    const message = JSON.parse(data);
    const call = pending.get(message.id);
    if (!call) return;
    pending.delete(message.id);
    if (message.error) call.reject(new Error(message.error.message));
    else call.resolve(message.result);
  };
  return (method, params = {}) =>
    new Promise((done, fail) => {
      const timer = setTimeout(() => fail(new Error(`CDP timeout: ${method} ${JSON.stringify(params).slice(0, 120)}`)), 15_000);
      pending.set(++id, {
        resolve: (value) => (clearTimeout(timer), done(value)),
        reject: (error) => (clearTimeout(timer), fail(error)),
      });
      ws.send(JSON.stringify({ id, method, params }));
    });
}

const VIEWPORTS = {
  desktop: { width: 1200, height: 800, deviceScaleFactor: 1, mobile: false },
  phone: { width: 390, height: 760, deviceScaleFactor: 3, mobile: true },
};
const DURATION_MS = 7000;

/** Paced by the clock, like a real wheel: don't wait for the acknowledgement. */
function wheel(cdp, at, deltaY, pauseMs) {
  cdp('Input.dispatchMouseEvent', { type: 'mouseWheel', ...at, deltaX: 0, deltaY }).catch(() => {});
  return sleep(pauseMs);
}

/** Each input scrolls up for DURATION_MS or until history is exhausted. */
const INPUTS = {
  desktop: {
    slow: (cdp, at) => wheel(cdp, at, -40, 50),
    fast: (cdp, at) => wheel(cdp, at, -120, 16),
    momentum: (cdp, at) =>
      cdp('Input.synthesizeScrollGesture', { ...at, yDistance: 2500, speed: 4000, gestureSourceType: 'mouse', preventFling: false }).then(() => sleep(250)),
  },
  phone: {
    'touch-slow': (cdp, at) => swipe(cdp, at, 400, 8, true),
    'touch-fling': (cdp, at) => swipe(cdp, at, 400, 50, false).then(() => sleep(250)),
  },
};

/**
 * A finger dragging down by `step` px per 16 ms; `rest` stops it before lifting,
 * so there is no momentum. (A synthesized scroll gesture sends no touch moves here.)
 */
async function swipe(cdp, at, distance, step, rest) {
  const touch = (type, y) => cdp('Input.dispatchTouchEvent', { type, touchPoints: y === undefined ? [] : [{ x: at.x, y }] });
  await touch('touchStart', at.y);
  for (let y = step; y <= distance; y += step) {
    await touch('touchMove', at.y + y);
    await sleep(16);
  }
  if (rest) {
    await sleep(120);
    await touch('touchMove', at.y + distance);
  }
  await touch('touchEnd');
}

/** `avatar`: with the 3D character; `avatar-stream`: and a reply streaming in. */
const VARIANTS = ['', 'avatar', 'avatar-stream'];

async function run(cdp, viewport, input, delay, variant) {
  const view = VIEWPORTS[viewport];
  const evaluate = async (expression) => (await cdp('Runtime.evaluate', { expression, returnByValue: true })).result.value;
  await cdp('Emulation.setDeviceMetricsOverride', view);
  await cdp('Emulation.setTouchEmulationEnabled', { enabled: view.mobile, maxTouchPoints: 5 });
  await cdp('Page.navigate', { url: `${origin}/?delay=${delay}&run=${input}&avatar=${variant ? 1 : 0}` });
  await sleep(1200);
  if (variant) {
    for (let i = 0; i < 100 && !(await evaluate('document.querySelector("[data-character-status=live]") !== null')); i++) await sleep(100);
    await sleep(500);
  }
  if (variant === 'avatar-stream') await evaluate('window.__stream()');
  const at = { x: Math.round(view.width / 2), y: Math.round(view.height * (view.mobile ? 0.25 : 0.5)) };
  if (!view.mobile) await cdp('Input.dispatchMouseEvent', { type: 'mouseMoved', ...at });
  await evaluate('window.__scroll.start()');
  const started = Date.now();
  while (Date.now() - started < DURATION_MS) {
    await INPUTS[viewport][input](cdp, at);
    if (await evaluate('!window.__probe.hasMore && document.querySelector(".scroll-thin").scrollTop < 1')) break;
  }
  await sleep(600);
  if (process.env.WHY) console.error(await evaluate('window.__why'));
  return evaluate('window.__scroll.stop()');
}

/** Content shrinking under a pinned reader must not unpin; a small wheel up must. */
async function checkPin(cdp) {
  const evaluate = async (expression) => (await cdp('Runtime.evaluate', { expression, returnByValue: true })).result.value;
  await cdp('Emulation.setDeviceMetricsOverride', VIEWPORTS.desktop);
  await cdp('Page.navigate', { url: `${origin}/?delay=50&run=pin` });
  await sleep(1200);
  const fromBottom = 'const e = document.querySelector(".scroll-thin"); Math.round(e.scrollHeight - e.scrollTop - e.clientHeight)';
  const step = async (label, expression) => {
    await evaluate(expression);
    await sleep(250);
    console.log(`  ${label}: ${await evaluate(`{ ${fromBottom} }`)} px from the bottom`);
  };
  console.log('pinning:');
  await step('footer opens', 'window.__footer(600)');
  await step('footer closes', 'window.__footer(0)');
  await step('content grows (expect 0)', 'window.__footer(400)');
  await cdp('Input.dispatchMouseEvent', { type: 'mouseWheel', x: 600, y: 400, deltaX: 0, deltaY: -5 });
  await step('5 px wheel up', '0');
  await step('content grows (expect the reader left there)', 'window.__footer(700)');
}

/** Screenshots of the chat with the character, at several widths. */
async function shoot(cdp, dir) {
  const evaluate = async (expression) => (await cdp('Runtime.evaluate', { expression, returnByValue: true })).result.value;
  mkdirSync(dir, { recursive: true });
  for (const width of [900, 1150, 1600]) {
    for (const inset of [0, 340]) {
      await cdp('Emulation.setDeviceMetricsOverride', { width, height: 850, deviceScaleFactor: 1, mobile: false });
      await cdp('Page.navigate', { url: `${origin}/?delay=50&avatar=1&inset=${inset}&run=${width}` });
      await sleep(3500);
      const layout = await evaluate(`(() => {
        const x = (s) => { const e = document.querySelector(s); if (!e) return null; const r = e.getBoundingClientRect(); return Math.round(r.left) + '-' + Math.round(r.right); };
        const gl = document.createElement('canvas').getContext('webgl2');
        const info = gl?.getExtension('WEBGL_debug_renderer_info');
        return { column: x('[data-turn-id]'), composer: x('[data-testid=composer]'), character: x('[data-testid=character-3d]'), status: document.querySelector('[data-character-status]')?.dataset.characterStatus, gpu: info && gl.getParameter(info.UNMASKED_RENDERER_WEBGL) };
      })()`);
      console.log(`  ${width}px, overview ${inset ? 'open' : 'collapsed'}: ${JSON.stringify(layout)}`);
      const { data } = await cdp('Page.captureScreenshot', { format: 'png' });
      writeFileSync(join(dir, `${width}-${inset ? 'overview' : 'collapsed'}.png`), Buffer.from(data, 'base64'));
    }
  }
}

/** With real input: the empty box lets clicks through, scrolling works over the character, and it drags. */
async function checkAvatar(cdp) {
  const evaluate = async (expression) => (await cdp('Runtime.evaluate', { expression, returnByValue: true })).result.value;
  const load = async () => {
    await cdp('Page.navigate', { url: `${origin}/?delay=50&avatar=1&run=check` });
    for (let i = 0; i < 100 && !(await evaluate('document.querySelector("[data-character-status=live]") !== null')); i++) await sleep(100);
    await sleep(1500);
  };
  const box = () => evaluate('(() => { const r = document.querySelector("[data-testid=character-3d]").getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height }; })()');
  const top = () => evaluate('Math.round(document.querySelector(".scroll-thin").scrollTop)');
  console.log('character:');

  await cdp('Emulation.setDeviceMetricsOverride', { width: 900, height: 850, deviceScaleFactor: 1, mobile: false });
  await cdp('Emulation.setTouchEmulationEnabled', { enabled: false });
  await load();
  let r = await box();
  const under = (x, y) => evaluate(`(() => { const e = document.elementFromPoint(${x}, ${y}); return e.closest('[data-testid=character-3d-layer]') ? 'character' : 'chat'; })()`);
  console.log(`  corner of its box hits the ${await under(r.x + 3, r.y + 3)}`);
  const middle = { x: Math.round(r.x + r.w / 2), y: Math.round(r.y + r.h * 0.45) };
  let before = await top();
  await cdp('Input.dispatchMouseEvent', { type: 'mouseMoved', ...middle });
  await sleep(300);
  console.log(`  hover on it shows controls: ${await evaluate('document.querySelector("[aria-label=\\"Large size\\"]") !== null')}`);
  wheel(cdp, middle, -200, 0);
  await sleep(500);
  console.log(`  wheel over it scrolled the chat by ${before - (await top())} px`);
  const mouse = (type, x, y) => cdp('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1 });
  await mouse('mousePressed', middle.x, middle.y);
  for (let i = 1; i <= 10; i++) await mouse('mouseMoved', middle.x - i * 20, middle.y - i * 10);
  await mouse('mouseReleased', middle.x - 200, middle.y - 100);
  await sleep(300);
  console.log(`  mouse drag moved it by ${Math.round((await box()).x - r.x)}, ${Math.round((await box()).y - r.y)} px`);

  await cdp('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
  await evaluate('localStorage.clear()');
  await load();
  r = await box();
  const finger = { x: Math.round(r.x + r.w / 2), y: Math.round(r.y + r.h * 0.45) };
  before = await top();
  await swipe(cdp, finger, 200, 12, true);
  await sleep(500);
  console.log(`  touch swipe over it scrolled the chat by ${before - (await top())} px, moved it by ${Math.round((await box()).x - r.x)} px`);
  before = await top();
  const touch = (type, x, y) => cdp('Input.dispatchTouchEvent', { type, touchPoints: x === undefined ? [] : [{ x, y }] });
  await touch('touchStart', finger.x, finger.y);
  await sleep(600);
  for (let i = 1; i <= 10; i++) {
    await touch('touchMove', finger.x - i * 20, finger.y - i * 10);
    await sleep(16);
  }
  await touch('touchEnd');
  await sleep(300);
  console.log(`  hold then drag moved it by ${Math.round((await box()).x - r.x)} px, chat scrolled ${before - (await top())} px`);
  await cdp('Emulation.setTouchEmulationEnabled', { enabled: false });
  await evaluate('localStorage.clear()');
}

const filter = process.argv.slice(2).join(' ').split(' ').filter(Boolean);
try {
  const cdp = await connect();
  await cdp('Page.enable');
  if (process.env.SHOTS) {
    await shoot(cdp, resolve(repo, process.env.SHOTS));
    filter.push('nothing');
  }
  const rows = {};
  for (const [viewport, inputs] of Object.entries(INPUTS)) {
    for (const input of Object.keys(inputs)) {
      for (const delay of [50, 200, 500]) {
        for (const variant of VARIANTS) {
          // Phones show the bot's picture instead of the 3D character.
          if (variant && viewport === 'phone') continue;
          const words = [viewport, input, String(delay), variant || 'plain'];
          if (!filter.every((f) => words.includes(f))) continue;
          rows[words.join(' ')] = await run(cdp, viewport, input, delay, variant);
          process.stderr.write('.');
        }
      }
    }
  }
  process.stderr.write('\n');
  console.table(rows);
  if (!filter.length || filter.includes('pin')) await checkPin(cdp);
  if (!filter.length || filter.includes('character')) await checkAvatar(cdp);
} finally {
  chrome.kill();
  await sleep(500);
  sway.kill();
  server.close();
  await sleep(300);
  rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
}
