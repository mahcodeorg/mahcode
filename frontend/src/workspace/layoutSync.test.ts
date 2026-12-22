import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { LayoutDocument, WorkspaceLayout } from '../api/uiState';
import type { HttpMethod, WorkspaceHttpClient } from '../api/workspacesHttp';
import { createDefaultSessionLayout } from '../layout/model';
import { LayoutSyncClient } from '../layout/sync';
import { closeSessionOp, focusedSessionId, openSessionOp } from './layoutOps';

// The sync glue `useWorkspaceLayout` relies on: ops replayed on a 409 rebase,
// remote events applied by revision, and edits kept while a write is in flight.
const doc = (revision: number, layout: WorkspaceLayout): LayoutDocument => ({ workspace_id: 'w1', revision, layout });

describe('layout sync glue', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('replays an open op on the server layout after a 409', async () => {
    const base = createDefaultSessionLayout('s1', 't1', 'g1');
    const remote = openSessionOp('s9', { tabId: 'tr', groupId: 'gr' })(base);
    let calls = 0;
    const request = vi.fn(async (_m: HttpMethod, _p: string, body?: unknown) => {
      const req = body as { base_revision: number; layout: WorkspaceLayout };
      if (calls++ === 0) throw { error: 'revision_conflict', current: doc(5, remote) };
      return doc(req.base_revision + 1, req.layout);
    });
    const client: WorkspaceHttpClient = { request: <T,>(m: HttpMethod, p: string, b?: unknown) => request(m, p, b) as Promise<T> };
    const sync = new LayoutSyncClient({ workspaceId: 'w1', client, initialRevision: 1, initialLayout: base });
    const op = openSessionOp('s2', { tabId: 't2', groupId: 'g2' });
    sync.update(op(base), (b) => op(b ?? base));
    const saved = await sync.flushNow();
    expect(saved?.revision).toBe(6);
    const refs = Object.values(saved!.layout!.tabs).map((t) => t.ref).sort();
    expect(refs).toEqual(['s1', 's2', 's9']);
    expect(focusedSessionId(saved!.layout)).toBe('s2');
  });

  it('applies remote events only when newer and notifies', () => {
    const base = createDefaultSessionLayout('s1', 't1', 'g1');
    const onChange = vi.fn();
    const sync = new LayoutSyncClient({
      workspaceId: 'w1',
      client: { request: async () => undefined as never },
      initialRevision: 3,
      initialLayout: base,
      onChange,
    });
    const next = closeSessionOp('s1')(base);
    expect(sync.applyRemote(3, next)).toBe(false);
    expect(sync.applyRemote(4, next)).toBe(true);
    expect(onChange).toHaveBeenCalledWith(next, 4);
  });

  it('keeps an edit made while a write is in flight', async () => {
    const base = createDefaultSessionLayout('s1', 't1', 'g1');
    let release: (d: LayoutDocument) => void = () => undefined;
    const request = vi.fn(
      (_m: HttpMethod, _p: string, body?: unknown) =>
        new Promise<LayoutDocument>((resolve) => {
          const req = body as { base_revision: number; layout: WorkspaceLayout };
          release = () => resolve(doc(req.base_revision + 1, req.layout));
        }),
    );
    const client: WorkspaceHttpClient = { request: <T,>(m: HttpMethod, p: string, b?: unknown) => request(m, p, b) as Promise<T> };
    const sync = new LayoutSyncClient({ workspaceId: 'w1', client, initialRevision: 1, initialLayout: base });
    sync.update(base);
    const flushing = sync.flushNow();
    const edited = openSessionOp('s2', { tabId: 't2', groupId: 'g2' })(base);
    sync.update(edited);
    release(doc(2, base));
    await flushing;
    expect(sync.layout).toBe(edited);
    expect(sync.isDirty).toBe(true);
  });

  it('keeps local tabs on 409 when no rebase op is supplied', async () => {
    const base = createDefaultSessionLayout('s1', 't1', 'g1');
    const remote = openSessionOp('s9', { tabId: 'tr', groupId: 'gr' })(base);
    const local = openSessionOp('s2', { tabId: 't2', groupId: 'g2' })(base);
    let calls = 0;
    const request = vi.fn(async (_m: HttpMethod, _p: string, body?: unknown) => {
      const req = body as { base_revision: number; layout: WorkspaceLayout };
      if (calls++ === 0) throw { error: 'revision_conflict', current: doc(5, remote) };
      return doc(req.base_revision + 1, req.layout);
    });
    const onChange = vi.fn();
    const client: WorkspaceHttpClient = { request: <T,>(m: HttpMethod, p: string, b?: unknown) => request(m, p, b) as Promise<T> };
    const sync = new LayoutSyncClient({ workspaceId: 'w1', client, initialRevision: 1, initialLayout: base, onChange });
    sync.update(local);
    const saved = await sync.flushNow();
    expect(saved?.revision).toBe(6);
    const refs = Object.values(saved!.layout!.tabs).map((t) => t.ref).sort();
    expect(refs).toEqual(['s1', 's2']);
    expect(focusedSessionId(saved!.layout)).toBe('s2');
    expect(onChange).toHaveBeenCalledWith(local, 6);
  });
});
