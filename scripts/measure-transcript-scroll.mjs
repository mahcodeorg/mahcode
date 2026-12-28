#!/usr/bin/env node
// Measures transcript scroll smoothness in headless Chrome while older history
// loads. Not part of CI. Needs `npm ci` in frontend/,
// Chrome and sway (headless, nothing appears on screen).
//
//   scripts/measure-transcript-scroll.mjs [filter]     e.g. "desktop fast 200"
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
for (let i = 0; i < 100 && !existsSync(join(runtime, 'wayland-1')); i++) await sleep(100);
const chrome = spawn(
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

async function run(cdp, viewport, input, delay) {
  const view = VIEWPORTS[viewport];
  const evaluate = async (expression) => (await cdp('Runtime.evaluate', { expression, returnByValue: true })).result.value;
  await cdp('Emulation.setDeviceMetricsOverride', view);
  await cdp('Emulation.setTouchEmulationEnabled', { enabled: view.mobile, maxTouchPoints: 5 });
  await cdp('Page.navigate', { url: `${origin}/?delay=${delay}&run=${input}` });
  await sleep(1200);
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

const filter = process.argv.slice(2).join(' ').split(' ').filter(Boolean);
try {
  const cdp = await connect();
  await cdp('Page.enable');
  const rows = {};
  for (const [viewport, inputs] of Object.entries(INPUTS)) {
    for (const input of Object.keys(inputs)) {
      for (const delay of [50, 200, 500]) {
        const words = [viewport, input, String(delay)];
        if (!filter.every((f) => words.includes(f))) continue;
        rows[words.join(' ')] = await run(cdp, viewport, input, delay);
        process.stderr.write('.');
      }
    }
  }
  process.stderr.write('\n');
  console.table(rows);
  if (!filter.length || filter.includes('pin')) await checkPin(cdp);
} finally {
  chrome.kill();
  await sleep(500);
  sway.kill();
  server.close();
  await sleep(300);
  rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
}
