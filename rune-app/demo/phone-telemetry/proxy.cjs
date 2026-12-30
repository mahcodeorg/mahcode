// Proxies :4142 -> throwaway daemon :4141, serving the fixture models and messages so web
// and app show the exact same chat and token usage.
const http = require('http');
const net = require('net');
const fs = require('fs');
const path = require('path');

const FIX = path.join(__dirname, 'fixtures');
const models = JSON.parse(fs.readFileSync(path.join(FIX, 'models.json'), 'utf8')).map((m) => ({
  id: m.id,
  name: m.name,
  provider: m.provider,
  contextWindowTokens: m.context_window,
  isActive: m.is_default,
}));
const gardenerMsgs = JSON.parse(fs.readFileSync(path.join(FIX, 'm_s-gardener.json'), 'utf8'));
const demoMsgs = JSON.parse(fs.readFileSync(path.join(FIX, 'm_s-demo.json'), 'utf8'));

const gardenerSid = process.argv[2] || '';
const demoSid = process.argv[3] || '';
const token = process.argv[4] || process.env.DAEMON_TOKEN || '';

const server = http.createServer((req, res) => {
  const p = req.url.split('?')[0];
  const send = (o) => {
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(JSON.stringify(o));
  };
  if (p === '/api/models') return send(models);
  if (gardenerSid && p === `/api/sessions/${gardenerSid}/messages`) {
    return send(gardenerMsgs);
  }
  if (demoSid && p === `/api/sessions/${demoSid}/messages`) {
    return send(demoMsgs);
  }
  const headers = { ...req.headers, host: '127.0.0.1:4141' };
  if (headers.origin) headers.origin = 'http://127.0.0.1:4141';
  if (token) {
    headers.authorization = `Bearer ${token}`;
  }
  const o = http.request(
    { host: '127.0.0.1', port: 4141, path: req.url, method: req.method, headers },
    (r) => {
      res.writeHead(r.statusCode, r.headers);
      r.pipe(res);
    },
  );
  o.on('error', () => {
    res.writeHead(502);
    res.end();
  });
  req.pipe(o);
});

server.on('upgrade', (req, socket, head) => {
  const up = net.connect(4141, '127.0.0.1', () => {
    const raw = [`${req.method} ${req.url} HTTP/${req.httpVersion}`];
    for (let i = 0; i < req.rawHeaders.length; i += 2) {
      const k = req.rawHeaders[i].toLowerCase();
      if (k === 'host' || k === 'origin' || (token && k === 'authorization')) continue;
      raw.push(`${req.rawHeaders[i]}: ${req.rawHeaders[i + 1]}`);
    }
    raw.push('Host: 127.0.0.1:4141');
    raw.push('Origin: http://127.0.0.1:4141');
    if (token) {
      raw.push(`Authorization: Bearer ${token}`);
    }
    up.write(raw.join('\r\n') + '\r\n\r\n');
    if (head && head.length) up.write(head);
    socket.pipe(up);
    up.pipe(socket);
  });
  up.on('error', () => socket.destroy());
  socket.on('error', () => up.destroy());
});

server.listen(4142, '127.0.0.1');
