import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { BotView } from '../../api/bots';
import type { MessageRecord } from '../../api/types';
import { hydrateSession } from '../../session/hydrate';
import { initialSessionState, type TranscriptItem } from '../../session/state';
import { BotDirectoryContext } from '../bots/botDirectory';
import { AttachmentFetcherContext } from './Attachments';
import { ThinkingBlock } from './ThinkingBlock';
import { Transcript } from './Transcript';

const SID = '0f8fad5b-d9cb-469f-a165-70867728950e';
const IMG = '7c9e6679-7425-40de-944b-e07fc1f90ae7';
const PATH = `/home/u/.local/share/mahcode/transcripts/attachments/${SID}/${IMG}.png`;

function render(text: string): string {
  return renderToStaticMarkup(
    <AttachmentFetcherContext.Provider value={() => Promise.resolve(new Blob())}>
      <Transcript items={[{ kind: 'user', key: 'u1', text }]} running={false} retry={null} loaded />
    </AttachmentFetcherContext.Provider>,
  );
}

describe('Transcript user images', () => {
  it('renders attachment paths inside the user bubble alongside text', () => {
    const html = render(`what is this?\n\n${PATH}`);
    expect(html).toContain('what is this?');
    expect(html).not.toContain(PATH);
    expect(html).toContain('aria-label="Loading image"');
    const bubbleStart = html.indexOf('max-w-[80%] rounded-xl border border-chat-user-border bg-chat-user-surface');
    const imgIdx = html.indexOf('aria-label="Loading image"');
    const textIdx = html.indexOf('what is this?');
    expect(bubbleStart).toBeGreaterThan(-1);
    expect(imgIdx).toBeGreaterThan(bubbleStart);
    expect(textIdx).toBeGreaterThan(imgIdx);
  });

  it('renders image-only messages inside the user bubble without a copy button', () => {
    const html = render(PATH);
    expect(html).toContain('aria-label="Loading image"');
    expect(html).toContain('max-w-[80%] rounded-xl border border-chat-user-border bg-chat-user-surface');
    expect(html).not.toContain('aria-label="Copy message"');
  });

  it('keeps plain messages as text', () => {
    const html = render('hello /tmp/a.png');
    expect(html).toContain('hello /tmp/a.png');
    expect(html).not.toContain('Loading image');
    expect(html).toContain('aria-label="Copy message"');
  });
});

describe('Transcript copy buttons', () => {
  it('renders a copy button for completed assistant messages but not while streaming', () => {
    const base = {
      kind: 'assistant' as const,
      key: 'a1',
      messageId: 'm1',
      startedAt: 1000,
      thinking: '',
      thinkingDone: true,
      content: 'Here is the answer',
      tools: [],
      durationMs: 1200,
    };
    const doneHtml = renderToStaticMarkup(
      <Transcript items={[{ ...base, streaming: false }]} running={false} retry={null} loaded />,
    );
    expect(doneHtml).toContain('aria-label="Copy message"');

    const streamingHtml = renderToStaticMarkup(
      <Transcript items={[{ ...base, streaming: true }]} running retry={null} loaded />,
    );
    expect(streamingHtml).not.toContain('aria-label="Copy message"');
  });
});

describe('Transcript tool grouping', () => {
  const toolTurnItem = {
    kind: 'assistant' as const,
    key: 'a1',
    messageId: 'm1',
    startedAt: 1000,
    thinking: '',
    thinkingDone: true,
    content: 'Checking files',
    tools: [
      { callId: 'r1', name: 'read', args: { path: 'a.ts' }, output: 'ok', isError: false, completed: true },
      { callId: 'g1', name: 'glob', args: { pattern: '*.ts' }, output: 'a.ts', isError: false, completed: true },
      {
        callId: 'e1',
        name: 'edit',
        args: { path: 'a.ts', old_string: 'a', new_string: 'b' },
        output: 'ok',
        isError: false,
        completed: true,
      },
    ],
    durationMs: 500,
    streaming: false,
  };

  it('groups consecutive quiet tools into QuietToolGroup while keeping diff cards standalone in a running turn', () => {
    const html = renderToStaticMarkup(
      <Transcript items={[toolTurnItem]} running retry={null} loaded />,
    );
    expect(html).toContain('quiet-tool-group');
    expect(html).toContain('Read 1 file, searched 1 time');
    expect(html).toContain('data-call-id="e1"');
  });

  it('folds tools behind TurnHeader when finished while keeping final assistant text visible', () => {
    const html = renderToStaticMarkup(
      <Transcript items={[toolTurnItem]} running={false} retry={null} loaded />,
    );
    expect(html).toContain('data-testid="turn-header"');
    expect(html).toContain('Worked for 0s');
    expect(html).toContain('aria-expanded="false"');
    expect(html).toContain('Checking files');
    expect(html).not.toContain('quiet-tool-group');
  });
});

describe('Transcript §6.3 styling', () => {
  it('centers prose at max-w-[46rem] with 14.5px/1.6 text and Thought for <duration>', () => {
    const html = renderToStaticMarkup(
      <Transcript
        items={[
          {
            kind: 'assistant',
            key: 'a1',
            messageId: 'm1',
            startedAt: 1000,
            thinking: 'Deep thought',
            thinkingDone: true,
            content: 'Final reply',
            tools: [],
            durationMs: 6000,
            streaming: false,
          },
        ]}
        running
        retry={null}
        loaded
      />,
    );
    expect(html).toContain('max-w-[46rem]');
    expect(html).toContain('text-[14.5px] leading-[1.6]');
    expect(html).toContain('Thought for 6s');

    const fallbackThought = renderToStaticMarkup(<ThinkingBlock text="Hmm" active={false} />);
    expect(fallbackThought).toContain('Thought');
    expect(fallbackThought).not.toContain('Thought for');
  });

  it('shows turn failure error text visibly right below Failed without expanding', () => {
    const html = renderToStaticMarkup(
      <Transcript
        items={[
          { kind: 'user', key: 'u1', text: 'Hi' },
          {
            kind: 'notice',
            key: 'n1',
            tone: 'error',
            text: "A locked bot can't use Antigravity: mahcode can't verify that Antigravity's own tools stay in the folder.",
          },
        ]}
        running={false}
        retry={null}
        loaded
      />,
    );
    expect(html).toContain('data-status="failed"');
    expect(html).toContain('Failed');
    expect(html).toContain("A locked bot can&#x27;t use Antigravity");
    // No pointless empty toggle chevron when the only item in the turn is the error notice.
    expect(html).not.toContain('aria-expanded=');
  });

  it('keeps tool steps collapsed while showing the error text visibly below Failed', () => {
    const html = renderToStaticMarkup(
      <Transcript
        items={[
          { kind: 'user', key: 'u1', text: 'Run check' },
          {
            kind: 'assistant',
            key: 'a1',
            messageId: 'm1',
            startedAt: 1000,
            thinking: null,
            thinkingDone: true,
            content: '',
            tools: [{ callId: 'r1', name: 'read', args: { path: 'a.ts' }, output: 'ok', isError: false, completed: true }],
            durationMs: 400,
            streaming: false,
          },
          { kind: 'notice', key: 'n1', tone: 'error', text: 'Provider exploded' },
        ]}
        running={false}
        retry={null}
        loaded
      />,
    );
    expect(html).toContain('aria-expanded="false"');
    expect(html).toContain('Failed');
    expect(html).toContain('Provider exploded');
    expect(html).not.toContain('quiet-tool-group');
  });

  it('renders notices as centered faint rows', () => {
    const html = renderToStaticMarkup(
      <Transcript
        items={[
          { kind: 'notice', key: 'n1', tone: 'error', text: 'Something failed' },
          { kind: 'notice', key: 'n2', tone: 'info', text: 'Context compacted' },
        ]}
        running
        retry={null}
        loaded
      />,
    );
    expect(html).toContain('justify-center');
    expect(html).toContain('Something failed');
    expect(html).toContain('Context compacted');
  });
});

describe('Transcript agent-to-agent origin cards', () => {
  it('renders first origin message as Task from, second as Message from, and user-typed as bubble', () => {
    const html = renderToStaticMarkup(
      <Transcript
        items={[
          {
            kind: 'user',
            key: 'u-task',
            text: 'Initial task prompt',
            originSessionId: 'origin-1',
            originTitle: 'Coordinator',
            createdAt: '2026-01-01T15:02:00Z',
          },
          {
            kind: 'assistant',
            key: 'a1',
            messageId: 'm1',
            startedAt: 1000,
            thinking: null,
            thinkingDone: true,
            content: 'Working on it',
            tools: [],
            durationMs: 500,
            streaming: false,
          },
          {
            kind: 'user',
            key: 'u-msg',
            text: 'Follow-up note',
            originSessionId: 'origin-2',
          },
          {
            kind: 'user',
            key: 'u-human',
            text: 'Typed by user',
          },
        ]}
        running={false}
        retry={null}
        loaded
        onOpenSession={() => {}}
      />,
    );
    expect(html).toContain('Task from');
    expect(html).toContain('Coordinator');
    expect(html).toContain('aria-label="Open Coordinator"');
    expect(html).toContain('From session');
    expect(html).toContain('another session');
    expect(html).toContain('aria-label="Open another session"');
    expect(html).toContain('Typed by user');
    expect(html).toContain('bg-chat-user-surface');
    expect(html.match(/data-testid="origin-message-card"/g)?.length).toBe(2);
    expect(html.match(/bg-chat-user-surface/g)?.length).toBe(1);
  });

  it('renders worker needs-input notice as a worker card even when originSessionId is set', () => {
    const html = renderToStaticMarkup(
      <Transcript
        items={[
          {
            kind: 'user',
            key: 'w-1',
            text: '[worker "Deploy" (w-sess-1) needs input (question): Proceed?]',
            originSessionId: 'w-sess-1',
            originTitle: 'Deploy',
          },
        ]}
        running={false}
        retry={null}
        loaded
      />,
    );
    expect(html).toContain('data-testid="worker-feedback-card"');
    expect(html).toContain('needs input (question)');
    expect(html).not.toContain('bg-chat-user-surface');
  });
});

describe('Transcript worker feedback cards', () => {
  it('renders worker wake messages as collapsible feedback cards instead of user bubbles', () => {
    const html = renderToStaticMarkup(
      <Transcript
        items={[
          {
            kind: 'user',
            key: 'u-worker',
            text: '[worker "Fix tests" (0f8fad5b-d9cb-469f-a165-70867728950e, workspace: main) finished: completed]\nAll suites green.',
          },
          {
            kind: 'user',
            key: 'u-normal',
            text: 'Thanks, ship it',
          },
        ]}
        running={false}
        retry={null}
        loaded
        onOpenSession={() => {}}
      />,
    );
    expect(html.match(/data-testid="worker-feedback-card"/g)?.length).toBe(1);
    expect(html.match(/bg-chat-user-surface/g)?.length).toBe(1);
    expect(html).toContain('Worker');
    expect(html).toContain('Fix tests');
    expect(html).toContain('max-h-[100px] overflow-hidden');
    expect(html).toContain('Show full report');
    expect(html).toContain('Thanks, ship it');
  });
});

describe('Transcript scheduled ping cards', () => {
  it('renders scheduled ping messages as collapsible scheduler cards instead of user bubbles', () => {
    const html = renderToStaticMarkup(
      <Transcript
        items={[
          {
            kind: 'user',
            key: 'u-ping',
            text: '[Scheduled ping — "OKX futures block check (every 3h)"]\nCheck 51024 status.',
            createdAt: '2026-01-01T15:05:00Z',
          },
          {
            kind: 'user',
            key: 'u-normal',
            text: 'Thanks, keep monitoring',
          },
        ]}
        running={false}
        retry={null}
        loaded
      />,
    );
    expect(html.match(/data-testid="scheduled-ping-card"/g)?.length).toBe(1);
    expect(html.match(/bg-chat-user-surface/g)?.length).toBe(1);
    expect(html).toContain('Scheduled ping');
    expect(html).toContain('OKX futures block check (every 3h)');
    expect(html).toContain('max-h-[100px] overflow-hidden');
    expect(html).toContain('Show full prompt');
    expect(html).toContain('Thanks, keep monitoring');
  });
});

describe('Transcript Telegram marker', () => {
  const html = (via?: 'telegram') =>
    renderToStaticMarkup(
      <Transcript items={[{ kind: 'user', key: 'u1', text: 'deploy', via }]} running={false} retry={null} loaded />,
    );

  it('marks only messages sent from Telegram', () => {
    expect(html('telegram')).toContain('via Telegram');
    expect(html()).not.toContain('via Telegram');
  });
});

describe('Transcript mail from another bot', () => {
  const sender = { kind: 'project', session_id: 'bot-1', name: 'Mahcode Manager', icon: 'avatar:200' } as unknown as BotView;
  const items: TranscriptItem[] = [
    { kind: 'user', key: 'm1', text: 'Please post this', originSessionId: 'bot-1', originTitle: 'Mahcode Manager' },
  ];
  const render = (managerSessionId?: string) =>
    renderToStaticMarkup(
      <BotDirectoryContext.Provider value={[sender]}>
        <Transcript items={items} running={false} retry={null} loaded managerSessionId={managerSessionId} />
      </BotDirectoryContext.Provider>,
    );

  it('draws a letter', () => {
    const html = render();
    expect(html).toContain('data-testid="bot-mail-card"');
    expect(html).not.toContain('data-testid="origin-message-row"');
  });

  it('keeps the task look when the sender manages this session', () => {
    const html = render('bot-1');
    expect(html).toContain('Task from');
    expect(html).not.toContain('data-testid="bot-mail-card"');
  });
});

describe('Transcript mail this bot sent', () => {
  const bot = (id: string, name: string) => ({ id, kind: 'project', session_id: id, name, icon: 'avatar:200' }) as unknown as BotView;
  const items = (failed: boolean) => [
    { kind: 'user', key: 'u', text: 'Is it done?', originSessionId: 'them', originTitle: 'Them' },
    {
      kind: 'assistant', key: 'a1', content: '', thinking: null, streaming: false, startedAt: 1, durationMs: 1,
      tools: [{ callId: 'c', name: 'send_message', args: { session_id: 'them', content: 'Yes, all done' }, output: failed ? 'session is busy' : '{}', isError: failed, completed: true }],
    },
    { kind: 'assistant', key: 'a2', content: 'I answered them.', thinking: null, tools: [], streaming: false, startedAt: 2, durationMs: 1 },
  ] as unknown as TranscriptItem[];
  const render = (failed: boolean) =>
    renderToStaticMarkup(
      <BotDirectoryContext.Provider value={[bot('me', 'Me'), bot('them', 'Them')]}>
        <Transcript sessionId="me" items={items(failed)} running={false} retry={null} loaded />
      </BotDirectoryContext.Provider>,
    );

  it('shows the sent letter once, outside the folded work, as a reply', () => {
    const html = render(false);
    expect(html.match(/data-testid="sent-mail-card"/g)).toHaveLength(1);
    expect(html.split('Yes, all done').length).toBe(2);
    expect(html.indexOf('bot-mail-card')).toBeLessThan(html.indexOf('sent-mail-card'));
    expect(html).toContain('>Sent<');
    expect(html).toContain('Reply');
    expect(html).toContain('I answered them.');
  });

  it('never calls a failed send sent', () => {
    const html = render(true);
    expect(html).toContain('Not delivered');
    expect(html).toContain('session is busy');
    expect(html).not.toContain('>Sent<');
  });
});

describe('Transcript realistic API-hydrated bot & worker messages', () => {
  it('renders cross-session, automation, and worker messages as cards while keeping only user-typed messages in user bubbles', () => {
    const botSessionId = 'b80167ac-0000-4000-8000-000000000001';
    const records: MessageRecord[] = [
      {
        id: 'm-user',
        session_id: botSessionId,
        role: 'user',
        content: 'Check the release status',
        thinking: null,
        token_usage: null,
        created_at: '2026-12-28T16:40:00.000Z',
        tool_calls: [],
        origin_session_id: null,
        origin_title: null,
      },
      {
        id: 'm-auto-origin',
        session_id: botSessionId,
        role: 'user',
        content: 'Новое в mailbox от коворкеров (автопроверка):\n\n### #174 · coworker → agent',
        thinking: null,
        token_usage: null,
        created_at: '2026-12-28T16:42:11.773Z',
        tool_calls: [],
        origin_session_id: 'abacd39f-0000-4000-8000-000000000002',
        origin_title: null,
        via: 'automation',
      },
      {
        id: 'm-auto-via-only',
        session_id: botSessionId,
        role: 'user',
        content: 'Mailbox watcher: new entry #175',
        thinking: null,
        token_usage: null,
        created_at: '2026-12-28T16:43:00.000Z',
        tool_calls: [],
        origin_session_id: null,
        origin_title: null,
        via: 'automation',
      },
      {
        id: 'm-worker',
        session_id: botSessionId,
        role: 'user',
        content:
          '[worker "OPS: scheduled checks" (8d887c61-5608-411d-9f5b-f83bef193439, workspace: repo-a) finished: completed]\nAll three checks passed.',
        thinking: null,
        token_usage: null,
        created_at: '2026-12-28T16:44:00.000Z',
        tool_calls: [],
        origin_session_id: '8d887c61-5608-411d-9f5b-f83bef193439',
        origin_title: 'OPS: scheduled checks',
      },
    ];
    const hydrated = hydrateSession(botSessionId, records, null, initialSessionState(botSessionId));
    const html = renderToStaticMarkup(
      <Transcript sessionId={botSessionId} items={hydrated.items} running={false} retry={null} loaded />,
    );
    expect(html.match(/data-testid="origin-message-card"/g)).toHaveLength(2);
    expect(html.match(/data-testid="worker-feedback-card"/g)).toHaveLength(1);
    expect(html.match(/bg-chat-user-surface/g)).toHaveLength(1);
    expect(html).toContain('Automation');
    expect(html).toContain('OPS: scheduled checks');
    expect(html).toContain('Check the release status');
  });
});
