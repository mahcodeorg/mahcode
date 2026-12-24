import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { BotView } from '../../api/bots';
import type { ApiClient } from '../../api/http';
import type { SessionRecord } from '../../api/types';
import type { MahcodeSocket } from '../../api/ws';
import type { ServerConfig } from '../../store/servers';
import { SessionPane } from './SessionPane';

function stubLocalStorage() {
  const store = new Map<string, string>();
  vi.stubGlobal('localStorage', {
    getItem: (k: string) => store.get(k) ?? null,
    setItem: (k: string, v: string) => store.set(k, v),
    removeItem: (k: string) => store.delete(k),
  });
}

const server: ServerConfig = {
  id: 'srv-1',
  name: 'Local',
  baseUrl: 'http://127.0.0.1:8080',
  token: '',
  kind: 'direct',
};

const api = {
  listMessages: async () => [],
  getSession: async () => null,
  listProcesses: async () => [],
  listTerminals: async () => [],
  getQuota: async () => null,
} as unknown as ApiClient;

const socket = {
  onMessage: () => () => undefined,
  onConnection: () => () => undefined,
  send: () => true,
  subscribe: () => undefined,
} as unknown as MahcodeSocket;

const baseRecord: SessionRecord = {
  id: 's1',
  project_id: 'p1',
  parent_session_id: null,
  agent: 'coder',
  title: 'Helper Bot',
  status: 'running',
  created_at: '2026-12-23T00:00:00Z',
  updated_at: '2026-12-23T00:00:00Z',
};

const baseBot: BotView = {
  id: 'b1',
  session_id: 's1',
  name: 'Helper Bot',
  status: 'running',
  compacting: false,
} as unknown as BotView;

function renderPane(record: SessionRecord, bot: BotView | null = null): string {
  return renderToStaticMarkup(
    <SessionPane
      api={api}
      socket={socket}
      server={server}
      sessionId={record.id}
      record={record}
      models={[]}
      connection="open"
      onOpenMenu={() => undefined}
      onSessionChanged={() => undefined}
      bot={bot}
    />,
  );
}

describe('SessionPane compaction lock without live WS event', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('shows CompactionProgressCard, Compacting header, and disabled composer when record.compacting is true', () => {
    stubLocalStorage();
    const html = renderPane({ ...baseRecord, compacting: true });
    expect(html).toContain('data-testid="compaction-progress-card"');
    expect(html).toContain('Compacting session…');
    expect(html).toContain('placeholder="Compacting session… chat is locked until it finishes"');
    expect(html).toMatch(/<textarea[^>]*disabled=""/);
    expect(html).toContain('cursor-not-allowed');
  });

  it('shows CompactionProgressCard, Compacting header, and disabled composer when bot.compacting is true', () => {
    stubLocalStorage();
    const html = renderPane({ ...baseRecord, compacting: false }, { ...baseBot, compacting: true });
    expect(html).toContain('data-testid="compaction-progress-card"');
    expect(html).toContain('Compacting session…');
    expect(html).toContain('placeholder="Compacting session… chat is locked until it finishes"');
    expect(html).toMatch(/<textarea[^>]*disabled=""/);
  });

  it('does not show CompactionProgressCard when neither record nor bot is compacting', () => {
    stubLocalStorage();
    const html = renderPane({ ...baseRecord, compacting: false }, { ...baseBot, compacting: false });
    expect(html).not.toContain('data-testid="compaction-progress-card"');
  });

  it('has no text box on the card', () => {
    stubLocalStorage();
    const html = renderPane({ ...baseRecord, compacting: true });
    expect(html).toContain('Reading the conversation');
    expect(html).not.toContain('<pre');
  });
});
