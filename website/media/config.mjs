import path from 'node:path';
import { fileURLToPath } from 'node:url';

export const MEDIA = path.dirname(fileURLToPath(import.meta.url));
export const REPO = path.resolve(MEDIA, '../..');
export const WORK = path.join(REPO, '.tmp/website-media');
export const OUT = path.join(REPO, 'website/src/assets/app');
export const BINARY = process.env.MAHCODE_BIN || `${process.env.HOME}/.cargo/bin/mahcode`;
export const CHROME = process.env.CHROME_BIN || '/usr/bin/google-chrome-stable';
export const PORT = Number(process.env.DEMO_PORT || 4199);
export const MODEL_PORT = Number(process.env.DEMO_MODEL_PORT || 4198);
export const AVATAR_PORT = Number(process.env.DEMO_AVATAR_PORT || 4197);
export const BASE = `http://127.0.0.1:${PORT}`;
export const MODEL = 'demo/demo-model';
/** Where the demo lives inside the sandbox: the only paths the UI can show. */
export const DEMO_HOME = '/home/demo';
export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
