// A scripted OpenAI-compatible model. The daemon's chat turns, workers,
// compactor and Bot Context updates all really run against it.
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { MODEL_PORT, WORK, sleep } from './config.mjs';
import { chatTurn } from './script-chat.mjs';
import { compaction, contextReply } from './script-memory.mjs';

/** Pacing, changed by the shots between takes. */
export const pace = { charsPerSecond: 260, thinkMs: 500, summaryCharsPerSecond: 190, contextMs: 1800 };

/** Replies marked `hold` wait here until the shot releases them. */
const gates = new Map();
const held = new Set();
function gate(name) {
  if (!gates.has(name)) {
    let open;
    const opened = new Promise((resolve) => (open = resolve));
    gates.set(name, { opened, open });
  }
  return gates.get(name);
}
export const release = (name) => {
  gate(name).open();
  // So a second take holds again.
  gates.delete(name);
};
export const holding = () => [...held];

const textOf = (content) =>
  typeof content === 'string' ? content : (content ?? []).map((part) => part.text ?? '').join('');

function answer(body) {
  const messages = body.messages.map((m) => ({ ...m, text: textOf(m.content) }));
  const system = messages.find((m) => m.role === 'system')?.text ?? '';
  const last = messages.at(-1)?.text ?? '';
  if (system.includes('compacting older conversation history'))
    return { content: compaction, speed: pace.summaryCharsPerSecond, think: 700 };
  const context = contextReply(system, last);
  if (context) return { ...context, speed: 2000, think: pace.contextMs };
  if (/3 to 5 word title/.test(last)) return { content: 'Tidepool work', speed: 2000, think: 0 };
  return { speed: pace.charsPerSecond, ...chatTurn(system, messages) };
}

async function stream(res, reply, body) {
  res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-cache' });
  const send = (data) => res.write(`data: ${JSON.stringify(data)}\n\n`);
  const delta = (d, finish = null) => send({ choices: [{ index: 0, delta: d, finish_reason: finish }] });
  if (reply.hold) {
    held.add(reply.hold);
    await gate(reply.hold).opened;
    held.delete(reply.hold);
  }
  await sleep(reply.think ?? pace.thinkMs);
  const content = reply.content ?? '';
  const step = Math.max(1, Math.round(reply.speed / 30));
  for (let i = 0; i < content.length && !res.destroyed; i += step) {
    delta({ content: content.slice(i, i + step) });
    await sleep((step / reply.speed) * 1000);
  }
  for (const [index, call] of (reply.tools ?? []).entries()) {
    await sleep(250);
    delta({
      tool_calls: [
        {
          index,
          id: `call_${Math.random().toString(36).slice(2, 10)}`,
          type: 'function',
          function: { name: call.name, arguments: JSON.stringify(call.args) },
        },
      ],
    });
  }
  delta({}, reply.tools?.length ? 'tool_calls' : 'stop');
  const prompt = reply.promptTokens ?? Math.round(JSON.stringify(body.messages).length / 4);
  send({ choices: [], usage: { prompt_tokens: prompt, completion_tokens: Math.round(content.length / 4) + 20 } });
  res.end('data: [DONE]\n\n');
}

export function startModel() {
  fs.mkdirSync(WORK, { recursive: true });
  const log = path.join(WORK, 'model.log');
  fs.writeFileSync(log, '');
  const server = http.createServer((req, res) => {
    let raw = '';
    req.on('data', (chunk) => (raw += chunk));
    req.on('end', async () => {
      if (req.url.endsWith('/models')) {
        res.writeHead(200, { 'content-type': 'application/json' });
        return res.end(JSON.stringify({ object: 'list', data: [{ id: 'demo-model', object: 'model' }] }));
      }
      if (!req.url.endsWith('/chat/completions')) return res.writeHead(404).end();
      const body = JSON.parse(raw);
      let reply;
      try {
        reply = answer(body);
      } catch (error) {
        reply = { content: 'ok', speed: 2000 };
        fs.appendFileSync(log, `ERROR ${error.stack}\n`);
      }
      const last = textOf(body.messages.at(-1)?.content).slice(0, 160).replace(/\n/g, ' ');
      fs.appendFileSync(log, `> ${body.messages.at(-1)?.role}: ${last}\n< ${JSON.stringify(reply).slice(0, 200)}\n`);
      await stream(res, reply, body);
    });
  });
  return new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(MODEL_PORT, '127.0.0.1', () => resolve(server));
  });
}
