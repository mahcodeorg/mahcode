// The real Transcript over the real history hook, with a fake daemon.
// Query: ?delay=200 (ms per page) &total=320 &images=1
import { useState } from 'react';
import { createRoot } from 'react-dom/client';
import '@fontsource-variable/geist';
import '@fontsource-variable/geist-mono';
import '../../src/index.css';
import type { ApiClient } from '../../src/api/http';
import type { MahcodeSocket } from '../../src/api/ws';
import { Transcript } from '../../src/components/session/Transcript';
import { useSession } from '../../src/session/useSession';
import { makeHistory, SESSION_ID } from './data';

const params = new URLSearchParams(location.search);
const delay = Number(params.get('delay') ?? 200);
const history = makeHistory(Number(params.get('total') ?? 320), params.get('images') !== '0');
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const probe = { requests: 0, hasMore: true, items: 0 };
Object.assign(window, { __probe: probe });

const api = {
  async listMessagesPage(_id: string, limit: number, before?: string) {
    if (before) probe.requests += 1;
    await sleep(before ? delay : 10);
    const end = before ? history.findIndex((m) => m.id === before) : history.length;
    const start = Math.max(0, end - limit);
    return { messages: history.slice(start, end), hasMore: start > 0 };
  },
  async getSession() {
    return { id: SESSION_ID, status: 'idle', title: 'harness' };
  },
} as unknown as ApiClient;

const off = () => () => {};
const socket = { connectionState: 'closed', onMessage: off, onState: off, onResume: off, subscribe: () => {}, send: () => false } as unknown as MahcodeSocket;

function Harness() {
  const session = useSession(api, socket, SESSION_ID);
  const { state } = session;
  probe.hasMore = state.hasMoreHistory;
  probe.items = state.items.length;
  // A block under the last message that can grow and shrink, like activity details.
  const [footer, setFooter] = useState(0);
  Object.assign(window, { __footer: setFooter });
  return (
    <div style={{ display: 'flex', flexDirection: 'column', height: '100dvh' }}>
      <Transcript
        sessionId={SESSION_ID}
        sessionStore={session.store}
        items={state.items}
        running={false}
        retry={null}
        loaded={state.loaded}
        hasMoreHistory={state.hasMoreHistory}
        loadingOlder={session.loadingOlder}
        onLoadMore={session.loadOlderHistory}
        onTrimToLatest={session.trimHistory}
        footer={footer ? <div style={{ height: footer }} /> : undefined}
      />
    </div>
  );
}

createRoot(document.getElementById('root')!).render(<Harness />);
