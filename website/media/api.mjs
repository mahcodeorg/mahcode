import { BASE, sleep } from './config.mjs';

export async function api(method, route, body) {
  const response = await fetch(BASE + route, {
    method,
    headers: { 'content-type': 'application/json' },
    body: body && JSON.stringify(body),
  });
  const text = await response.text();
  if (!response.ok) throw new Error(`${method} ${route}: ${response.status} ${text}`);
  return text ? JSON.parse(text) : null;
}

export async function tool(name, args) {
  const reply = await api('POST', '/api/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: args } });
  if (reply.error || reply.result?.isError) throw new Error(`${name}: ${JSON.stringify(reply)}`);
  return reply.result.structuredContent;
}

export async function until(what, check, ms = 30_000) {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(200)) {
    const value = await check();
    if (value) return value;
  }
  throw new Error(`timed out waiting for ${what}`);
}

export const sessions = async () => {
  const list = await api('GET', '/api/sessions');
  return list.sessions ?? list;
};
