// The real Transcript over the real history hook, with a fake daemon, laid out
// like the chat column: transcript, composer and the 3D character's layer.
// Query: ?delay=200 (ms per page) &total=320 &images=1 &avatar=1 &inset=0
import { useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import '@fontsource-variable/geist';
import '@fontsource-variable/geist-mono';
import '../../src/index.css';
import type { ApiClient } from '../../src/api/http';
import type { MahcodeSocket } from '../../src/api/ws';
import type { BotView } from '../../src/api/bots';
import { useCharacter3d } from '../../src/components/avatar3d/useCharacter3d';
import { Transcript } from '../../src/components/session/Transcript';
import { useSession } from '../../src/session/useSession';
import { makeHistory, SESSION_ID } from './data';

const params = new URLSearchParams(location.search);
const delay = Number(params.get('delay') ?? 200);
const history = makeHistory(Number(params.get('total') ?? 320), params.get('images') !== '0');
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const probe = { requests: 0, hasMore: true, items: 0 };
Object.assign(window, { __probe: probe });

const file = async (path: string) => (await fetch(path)).arrayBuffer();
const bot = params.get('avatar') === '1' ? ({ id: 'b1', icon: '3d:miku', kind: 'personal' } as unknown as BotView) : null;
const inset = Number(params.get('inset') ?? 0);

const api = {
  getCharacterModel: (id: string) => file(`/avatars/models/${id}.vrm`),
  getCharacterAnimation: (clip: string) => file(`/avatars/vrma/${clip.split('_').map((w) => w[0]!.toUpperCase() + w.slice(1)).join('')}.vrma`),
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
  const columnRef = useRef<HTMLDivElement>(null);
  const [running, setRunning] = useState(false);
  const [scrollbarWidth, setScrollbarWidth] = useState(0);
  const character3d = useCharacter3d({
    api, serverId: 'harness', bot, running, compacting: false, asking: false, waitingOn: 0,
    replies: session.store, inset, transcriptRef: columnRef,
  });
  // A reply streaming in below the reader.
  Object.assign(window, {
    __stream: () => {
      setRunning(true);
      let words = 0;
      setInterval(() => {
        const delta = words++ % 25 === 24 ? 'the end of a paragraph.\n\n' : 'streaming words ';
        session.store.dispatch({ type: 'server', now: Date.now(), message: { kind: 'event', type: 'token_delta', session_id: SESSION_ID, message_id: 'live', delta } });
      }, 40);
    },
  });
  return (
    <div className="relative flex min-w-0 flex-col" style={{ height: '100dvh' }}>
      <div ref={columnRef} className="relative flex min-h-0 flex-1 flex-col">
        <Transcript
          sessionId={SESSION_ID}
          sessionStore={session.store}
          items={state.items}
          running={running}
          retry={null}
          loaded={state.loaded}
          hasMoreHistory={state.hasMoreHistory}
          loadingOlder={session.loadingOlder}
          onLoadMore={session.loadOlderHistory}
          onTrimToLatest={session.trimHistory}
          onScrollbarWidth={setScrollbarWidth}
          insetRight={inset}
          footer={footer ? <div style={{ height: footer }} /> : undefined}
        />
      </div>
      <div style={{ paddingRight: inset + scrollbarWidth }}>
        <div className="px-4 pb-3 sm:px-8">
          <div data-testid="composer" className="mx-auto h-24 w-full max-w-[46rem] rounded-xl border border-border bg-surface p-3 text-sm text-faint">
            Ask anything
          </div>
        </div>
      </div>
      {character3d.layer}
    </div>
  );
}

createRoot(document.getElementById('root')!).render(<Harness />);
