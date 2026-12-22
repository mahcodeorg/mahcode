import { describe, expect, it } from 'vitest';
import {
  botRoutes,
  compactBot,
  createBot,
  deleteBot,
  getBot,
  listBots,
  listProjectBots,
  updateBot,
} from './bots';
import type { HttpMethod, WorkspaceHttpClient } from './workspacesHttp';

function mockClient(response: unknown = {}) {
  const calls: Array<{ method: HttpMethod; path: string; body?: unknown }> = [];
  const client: WorkspaceHttpClient = {
    async request<T>(method: HttpMethod, path: string, body?: unknown): Promise<T> {
      calls.push({ method, path, body });
      return response as T;
    },
  };
  return { client, calls };
}

describe('bots API helpers', () => {
  it('builds URL paths with proper encoding', () => {
    expect(botRoutes.list()).toBe('/api/bots');
    expect(botRoutes.list('proj/a b')).toBe('/api/bots?project_id=proj%2Fa%20b');
    expect(botRoutes.projectBots('proj 1')).toBe('/api/projects/proj%201/bots');
    expect(botRoutes.bot('bot/1')).toBe('/api/bots/bot%2F1');
    expect(botRoutes.compact('bot/1')).toBe('/api/bots/bot%2F1/compact');
  });

  it('calls listBots and listProjectBots with GET', async () => {
    const { client, calls } = mockClient([]);
    await listBots(client);
    await listBots(client, 'p1');
    await listProjectBots(client, 'p1');
    expect(calls).toEqual([
      { method: 'GET', path: '/api/bots', body: undefined },
      { method: 'GET', path: '/api/bots?project_id=p1', body: undefined },
      { method: 'GET', path: '/api/projects/p1/bots', body: undefined },
    ]);
  });

  it('serializes createBot, getBot, updateBot, deleteBot, and compactBot requests', async () => {
    const { client, calls } = mockClient({ id: 'b1' });
    await createBot(client, 'p1', {
      name: 'Release',
      icon: 'shield',
      color: 'blue',
      instructions: 'Coordinate releases',
      auto_compact_tokens: 200_000,
    });
    await getBot(client, 'b1');
    await updateBot(client, 'b1', { instructions: 'Updated charter', compactor_model: null });
    await compactBot(client, 'b1');
    await deleteBot(client, 'b1');

    expect(calls).toEqual([
      {
        method: 'POST',
        path: '/api/projects/p1/bots',
        body: {
          name: 'Release',
          icon: 'shield',
          color: 'blue',
          instructions: 'Coordinate releases',
          auto_compact_tokens: 200_000,
        },
      },
      { method: 'GET', path: '/api/bots/b1', body: undefined },
      {
        method: 'PATCH',
        path: '/api/bots/b1',
        body: { instructions: 'Updated charter', compactor_model: null },
      },
      { method: 'POST', path: '/api/bots/b1/compact', body: undefined },
      { method: 'DELETE', path: '/api/bots/b1', body: undefined },
    ]);
  });
});
