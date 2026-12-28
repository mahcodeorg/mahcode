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

function renderPane(record: SessionRecord, bot: BotView | null = null, desktopTabs = false): string {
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
      desktopTabs={desktopTabs}
    />,
  );
}

describe('SessionPane during a compaction known only from the record', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it.each([
    ['record.compacting', { ...baseRecord, compacting: true }, null],
    ['bot.compacting', { ...baseRecord, compacting: false }, { ...baseBot, compacting: true }],
  ])('keeps the composer usable and shows no card above it (%s)', (_name, record, bot) => {
    stubLocalStorage();
    const html = renderPane(record, bot);
    expect(html).toContain('placeholder="Message sends after compaction"');
    expect(html).not.toMatch(/<textarea[^>]*disabled=""/);
    expect(html).not.toContain('chat is locked');
    expect(html).not.toContain('progress-card');
  });

  it.each([
    ['record.compacting', { ...baseRecord, compacting: true }, null],
    ['bot.compacting', { ...baseRecord, compacting: false }, { ...baseBot, compacting: true }],
  ])('shows clickable Compacting context… at the bottom without a separate badge in desktopTabs mode (%s)', (_name, record, bot) => {
    stubLocalStorage();
    const html = renderPane(record, bot, true);
    expect(html).toContain('data-testid="activity-line"');
    expect(html).toContain('data-kind="compacting"');
    expect(html).toContain('aria-label="Inspect live compaction"');
    expect(html).toContain('Compacting context…');
    expect(html).not.toContain('<span>Compacting</span>');
  });
});
