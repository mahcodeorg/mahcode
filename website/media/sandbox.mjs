// The throwaway daemon. It runs under bubblewrap with a made-up /home/demo, so
// it cannot see the real home, data dir or config, and no real path can reach a
// frame.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import { BINARY, BASE, DEMO_HOME, MODEL, MODEL_PORT, PORT, WORK, sleep } from './config.mjs';
import { writeProjects } from './projects.mjs';
import { PERSONAL_FILES } from './script-personal.mjs';
import { MODELS } from './world-data.mjs';

const HOST_HOME = path.join(WORK, 'demo-home');

export const portBusy = (port) =>
  new Promise((resolve) => {
    const socket = net.connect(port, '127.0.0.1');
    socket.once('connect', () => (socket.destroy(), resolve(true)));
    socket.once('error', () => resolve(false));
  });

export function writeHome() {
  fs.rmSync(HOST_HOME, { recursive: true, force: true });
  const configDir = path.join(HOST_HOME, '.config/mahcode');
  fs.mkdirSync(configDir, { recursive: true });
  fs.writeFileSync(
    path.join(configDir, 'config.toml'),
    `model = "${MODEL}"
wirellm_url = "http://127.0.0.1:${MODEL_PORT}/v1"

[providers.kilo]
autodiscover = false

[providers.wirellm]
base_url = "http://127.0.0.1:${MODEL_PORT}/v1"
autodiscover = false

[providers.demo]
base_url = "http://127.0.0.1:${MODEL_PORT}/v1"
api_key = "demo"
autodiscover = false

[models."${MODEL}"]
name = "Demo model"
context_window_tokens = 200000
${Object.entries(MODELS)
  .map(([key, id]) => `
[models."${id}"]
name = "${key[0].toUpperCase()}${key.slice(1)}"
context_window_tokens = 200000
`)
  .join('')}`,
  );
  fs.writeFileSync(
    path.join(HOST_HOME, '.gitconfig'),
    '[user]\n\tname = Demo\n\temail = demo@example.com\n[init]\n\tdefaultBranch = main\n',
  );
  writeProjects(HOST_HOME);
  for (const [file, body] of Object.entries(PERSONAL_FILES)) {
    fs.mkdirSync(path.dirname(path.join(HOST_HOME, file)), { recursive: true });
    fs.writeFileSync(path.join(HOST_HOME, file), body);
  }
}

export async function startDaemon() {
  if (await portBusy(PORT)) throw new Error(`port ${PORT} is in use`);
  const masks = ['/usr/bin/claude', '/usr/bin/agy', '/usr/bin/codex']
    .filter((bin) => fs.existsSync(bin))
    .flatMap((bin) => ['--ro-bind', '/dev/null', fs.realpathSync(bin)]);
  const log = fs.openSync(path.join(WORK, 'daemon.log'), 'w');
  const child = spawn(
    'bwrap',
    [
      '--die-with-parent', '--unshare-pid', '--clearenv',
      '--ro-bind', '/usr', '/usr',
      '--symlink', 'usr/bin', '/bin', '--symlink', 'usr/lib', '/lib',
      '--symlink', 'usr/lib', '/lib64', '--symlink', 'usr/bin', '/sbin',
      '--ro-bind', '/etc', '/etc', '--proc', '/proc', '--dev', '/dev', '--tmpfs', '/tmp',
      '--bind', HOST_HOME, DEMO_HOME,
      '--ro-bind', BINARY, '/opt/mahcode',
      ...masks,
      '--setenv', 'PATH', '/usr/bin', '--setenv', 'HOME', DEMO_HOME,
      '--setenv', 'MAHCODE_DATA_DIR', `${DEMO_HOME}/.local/share/mahcode`,
      '--chdir', `${DEMO_HOME}/tidepool`,
      '/opt/mahcode', '--project', `${DEMO_HOME}/tidepool`, 'serve', '--port', String(PORT), '--host', '127.0.0.1',
    ],
    { stdio: ['ignore', log, log] },
  );
  for (let i = 0; i < 100; i++) {
    await sleep(200);
    if (child.exitCode !== null) throw new Error('daemon exited, see daemon.log');
    const ok = await fetch(`${BASE}/api/health`).then((r) => r.ok, () => false);
    if (ok) return child;
  }
  child.kill();
  throw new Error('daemon did not start');
}

export async function stopDaemon(child) {
  if (!child?.pid) return;
  child.kill('SIGTERM');
  for (let i = 0; i < 50 && (await portBusy(PORT)); i++) await sleep(100);
  if (await portBusy(PORT)) console.warn(`port ${PORT} is still busy`);
}
