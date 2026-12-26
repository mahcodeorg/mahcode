// Serves the repository's 3D characters to the sandboxed daemon, which would
// otherwise download them. Only Haru, Iro and the motion clips are offered.
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { AVATAR_PORT, REPO } from './config.mjs';

const ALLOWED = /^\/(models\/(haru|iro)\.vrm|vrma\/[A-Za-z]+\.vrma)$/;

export function startAvatarServer() {
  const server = http.createServer((req, res) => {
    const file = path.join(REPO, 'assets/avatars-3d', req.url);
    if (!ALLOWED.test(req.url) || !fs.existsSync(file)) return res.writeHead(404).end();
    res.writeHead(200, { 'content-type': 'application/octet-stream' });
    fs.createReadStream(file).pipe(res);
  });
  return new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(AVATAR_PORT, '127.0.0.1', () => resolve(server));
  });
}
