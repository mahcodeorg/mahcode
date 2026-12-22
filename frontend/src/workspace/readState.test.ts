import { describe, expect, it } from 'vitest';
import type { BotView } from '../api/bots';
import type { SessionRecord, SystemEvent } from '../api/types';
import { botRowStatus } from '../components/bots/botRowModel';
import { applySessionListEvent } from '../session/sessionListEvents';
import { NO_SESSION, trackRead, withSessionUnread, type ReadTracker } from './readState';
import { sessionPatchForEvent } from './workspaceEvents';

const bot = { session_id: 's', project_id: 'p', status: 'idle', unread: true } as BotView;
const record = (extra: Partial<SessionRecord> = {}): SessionRecord =>
  ({ id: 's', status: 'idle', unread: false, ...extra }) as SessionRecord;

/** One open session, driven the way the shell's effect drives it. */
function viewer(initial: SessionRecord) {
  let session = initial;
  let tracker: ReadTracker = NO_SESSION;
  let requests = 0;
  const render = (open = true) => {
    const step = trackRead(tracker, open ? session : null);
    tracker = step.tracker;
    if (!step.markRead) return;
    requests += 1;
    session = { ...session, unread: false, marked_unread: false };
    render();
  };
  return {
    render,
    patch(fields: Partial<SessionRecord>) {
      session = { ...session, ...fields };
      render();
    },
    receive(event: SystemEvent) {
      session = applySessionListEvent([session], event, 'now').sessions[0]!;
      session = { ...session, ...sessionPatchForEvent(event)?.fields };
      render();
    },
    row: () => botRowStatus(withSessionUnread(new Map([['p', [bot]]]), new Map([['s', session]])).get('p')![0]!),
    get requests() {
      return requests;
    },
  };
}

const finished: SystemEvent = { type: 'session_status_changed', session_id: 's', status: 'idle' };
const markedUnread: SystemEvent = { type: 'session_read_changed', session_id: 's', last_read_at: null, unread: true };

describe('reading the open session', () => {
  it('opening an unread bot sends one mark-read and drops its "New reply" label', () => {
    const view = viewer(record({ unread: true }));
    view.render();
    expect(view.requests).toBe(1);
    expect(view.row()).toBeNull();
  });

  it('reads a turn that finishes while the session is open', () => {
    const view = viewer(record({ status: 'running' }));
    view.render();
    view.receive(finished);
    expect(view.requests).toBe(1);
    expect(view.row()).toBeNull();
  });

  it('leaves an unopened session unread', () => {
    const [session] = applySessionListEvent([record({ status: 'running' })], finished, 'now').sessions;
    const [row] = withSessionUnread(new Map([['p', [{ ...bot, unread: false }]]]), new Map([['s', session!]])).get('p')!;
    expect(botRowStatus(row!)?.label).toBe('New reply');
  });

  it('keeps "mark as unread" on the open session, across refreshes, until a newer turn', () => {
    const view = viewer(record());
    view.render();
    view.patch({ unread: true, marked_unread: true });
    view.receive(markedUnread);
    view.patch({ marked_unread: undefined }); // a list refresh drops the client-only field
    expect(view.requests).toBe(0);
    expect(view.row()?.label).toBe('New reply');
    view.receive(finished);
    expect(view.requests).toBe(1);
    expect(view.row()).toBeNull();
  });

  it('does not hold a reply that finished while the read was being saved', () => {
    const view = viewer(record());
    view.render();
    view.receive({ type: 'session_read_changed', session_id: 's', last_read_at: 't', unread: true });
    expect(view.requests).toBe(1);
    expect(view.row()).toBeNull();
  });

  it('respects a mark made by another client, and reopening reads it', () => {
    const view = viewer(record());
    view.render();
    view.receive(markedUnread);
    expect(view.requests).toBe(0);
    view.render(false);
    view.render();
    expect(view.requests).toBe(1);
  });
});

describe('withSessionUnread', () => {
  it('keeps the bot list value when its session is not loaded', () => {
    expect(withSessionUnread(new Map([['p', [bot]]]), new Map()).get('p')![0]).toBe(bot);
  });
});
