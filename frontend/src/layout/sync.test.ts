import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { LayoutDocument, WorkspaceLayout } from '../api/uiState';
import { UI_SYNC_DEBOUNCE_MS } from '../api/uiState';
import type { HttpMethod, WorkspaceHttpClient } from '../api/workspacesHttp';
import { createDefaultSessionLayout, openTab } from './model';
import { LayoutSyncClient } from './sync';

function makeDoc(workspaceId: string, revision: number, layout: WorkspaceLayout | null): LayoutDocument {
  return { workspace_id: workspaceId, revision, layout };
}

function makeMockClient(
  impl?: (method: HttpMethod, path: string, body?: unknown) => Promise<unknown>,
) {
  const request = vi.fn(impl ?? (async () => undefined));
  const client: WorkspaceHttpClient = {
    request: <T>(method: HttpMethod, path: string, body?: unknown) =>
      request(method, path, body) as Promise<T>,
  };
  return { request, client };
}

describe('LayoutSyncClient', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('batches rapid updates into a single debounced PUT', async () => {
    const { request, client } = makeMockClient(async (_method, _path, body) => {
      const req = body as { base_revision: number; layout: WorkspaceLayout };
      return makeDoc('ws-1', req.base_revision + 1, req.layout);
    });
    const base = createDefaultSessionLayout('s1', 't1', 'g1');
    const sync = new LayoutSyncClient({
      workspaceId: 'ws-1',
      client,
      initialRevision: 1,
      initialLayout: base,
    });

    const step1 = openTab(base, { id: 't2', kind: 'session', ref: 's2' });
    const step2 = openTab(step1, { id: 't3', kind: 'diff', ref: 'src/a.ts' });
    sync.update(step1);
    vi.advanceTimersByTime(UI_SYNC_DEBOUNCE_MS - 50);
    sync.update(step2);

    expect(request).not.toHaveBeenCalled();
    expect(sync.layout).toBe(step2);

    await vi.advanceTimersByTimeAsync(UI_SYNC_DEBOUNCE_MS);
    expect(request).toHaveBeenCalledTimes(1);
    expect(request).toHaveBeenCalledWith('PUT', '/api/workspaces/ws-1/layout', {
      base_revision: 1,
      layout: step2,
    });
    expect(sync.revision).toBe(2);
    expect(sync.isDirty).toBe(false);
    sync.dispose();
  });

  it('rebases pending op on 409 revision_conflict and retries once', async () => {
    const initial = createDefaultSessionLayout('s1', 't1', 'g1');
    const remoteLayout = openTab(initial, { id: 't-remote', kind: 'session', ref: 's-remote' });
    const localLayout = openTab(initial, { id: 't-local', kind: 'diff', ref: 'README.md' });
    const onChange = vi.fn();

    let calls = 0;
    const { request, client } = makeMockClient(async (_method, _path, body) => {
      calls += 1;
      if (calls === 1) {
        throw {
          error: 'revision_conflict',
          current: makeDoc('ws-1', 5, remoteLayout),
        };
      }
      const req = body as { base_revision: number; layout: WorkspaceLayout };
      return makeDoc('ws-1', req.base_revision + 1, req.layout);
    });

    const sync = new LayoutSyncClient({
      workspaceId: 'ws-1',
      client,
      initialRevision: 1,
      initialLayout: initial,
      onChange,
    });

    sync.update(localLayout, (base) =>
      openTab(base ?? initial, { id: 't-local', kind: 'diff', ref: 'README.md' }),
    );
    const saved = await sync.flushNow();

    expect(request).toHaveBeenCalledTimes(2);
    expect(request).toHaveBeenNthCalledWith(1, 'PUT', '/api/workspaces/ws-1/layout', {
      base_revision: 1,
      layout: localLayout,
    });
    const expectedRebased = openTab(remoteLayout, { id: 't-local', kind: 'diff', ref: 'README.md' });
    expect(request).toHaveBeenNthCalledWith(2, 'PUT', '/api/workspaces/ws-1/layout', {
      base_revision: 5,
      layout: expectedRebased,
    });
    expect(saved?.revision).toBe(6);
    expect(sync.revision).toBe(6);
    expect(sync.layout).toEqual(expectedRebased);
    expect(onChange).toHaveBeenCalledWith(expectedRebased, 6);
    sync.dispose();
  });

  it('ignores a second conflict instead of retrying forever', async () => {
    const initial = createDefaultSessionLayout('s1', 't1', 'g1');
    const conflictErr = {
      body: {
        error: 'revision_conflict',
        current: makeDoc('ws-1', 3, initial),
      },
    };
    const { request, client } = makeMockClient(async () => {
      throw conflictErr;
    });

    const sync = new LayoutSyncClient({
      workspaceId: 'ws-1',
      client,
      initialRevision: 1,
      initialLayout: initial,
    });

    sync.update(openTab(initial, { id: 't2', kind: 'session', ref: 's2' }));
    await expect(sync.flushNow()).rejects.toBe(conflictErr);
    expect(request).toHaveBeenCalledTimes(2);
    sync.dispose();
  });

  it('ignores stale remote revisions and applies strictly newer ones', () => {
    const initial = createDefaultSessionLayout('s1', 't1', 'g1');
    const newer = openTab(initial, { id: 't2', kind: 'session', ref: 's2' });
    const onChange = vi.fn();
    const { client } = makeMockClient();

    const sync = new LayoutSyncClient({
      workspaceId: 'ws-1',
      client,
      initialRevision: 4,
      initialLayout: initial,
      onChange,
    });

    expect(sync.applyRemote(3, newer)).toBe(false);
    expect(sync.applyRemote(4, newer)).toBe(false);
    expect(sync.layout).toBe(initial);
    expect(onChange).not.toHaveBeenCalled();

    expect(sync.applyRemote(5, newer)).toBe(true);
    expect(sync.revision).toBe(5);
    expect(sync.layout).toBe(newer);
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenCalledWith(newer, 5);
    sync.dispose();
  });

  it('clears pending timer on dispose', async () => {
    const { request, client } = makeMockClient();
    const initial = createDefaultSessionLayout('s1', 't1', 'g1');
    const sync = new LayoutSyncClient({
      workspaceId: 'ws-1',
      client,
      initialRevision: 0,
      initialLayout: initial,
    });

    sync.update(openTab(initial, { id: 't2', kind: 'session', ref: 's2' }));
    sync.dispose();
    await vi.advanceTimersByTimeAsync(UI_SYNC_DEBOUNCE_MS * 2);
    expect(request).not.toHaveBeenCalled();
  });

  it('keeps edits made during a conflict round trip and rebases them', async () => {
    const initial = createDefaultSessionLayout('s1', 't1', 'g1');
    const remote = openTab(initial, { id: 't-remote', kind: 'session', ref: 'sr' });
    const first = openTab(initial, { id: 't-a', kind: 'diff', ref: 'a' });
    const addB = (b: WorkspaceLayout | null) => openTab(b ?? initial, { id: 't-b', kind: 'diff', ref: 'b' });
    let sync!: LayoutSyncClient;
    let calls = 0;
    const { client } = makeMockClient(async (_m, _p, body) => {
      calls += 1;
      const req = body as { base_revision: number; layout: WorkspaceLayout };
      if (calls === 1) throw { error: 'revision_conflict', current: makeDoc('ws-1', 5, remote) };
      sync.update(addB(req.layout), addB); // edit while retry is in flight
      return makeDoc('ws-1', 6, req.layout);
    });
    sync = new LayoutSyncClient({ workspaceId: 'ws-1', client, initialRevision: 1, initialLayout: initial });
    sync.update(first, (b) => openTab(b ?? initial, { id: 't-a', kind: 'diff', ref: 'a' }));
    await sync.flushNow();
    expect(sync.isDirty).toBe(true);
    const ids = sync.layout && JSON.stringify(sync.layout);
    expect(ids).toContain('t-b');
    expect(ids).toContain('t-a');
    expect(ids).toContain('t-remote');
    sync.dispose();
  });

  it('restores dirty state when the retry fails and reschedules a flush', async () => {
    const initial = createDefaultSessionLayout('s1', 't1', 'g1');
    const next = openTab(initial, { id: 't2', kind: 'session', ref: 's2' });
    let calls = 0;
    const { request, client } = makeMockClient(async (_m, _p, body) => {
      calls += 1;
      if (calls === 1) throw { error: 'revision_conflict', current: makeDoc('ws-1', 5, initial) };
      if (calls === 2) throw new Error('boom');
      const req = body as { layout: WorkspaceLayout };
      return makeDoc('ws-1', 7, req.layout);
    });
    const sync = new LayoutSyncClient({ workspaceId: 'ws-1', client, initialRevision: 1, initialLayout: initial });
    sync.update(next);
    await expect(sync.flushNow()).rejects.toThrow('boom');
    expect(sync.isDirty).toBe(true);
    sync.update(next); // schedule a timer-driven flush that fails then retries
    await vi.advanceTimersByTimeAsync(UI_SYNC_DEBOUNCE_MS * 4);
    expect(request.mock.calls.length).toBeGreaterThanOrEqual(3);
    expect(sync.isDirty).toBe(false);
    sync.dispose();
  });

  it('rebases local edits onto a remote layout while dirty', () => {
    const initial = createDefaultSessionLayout('s1', 't1', 'g1');
    const remote = openTab(initial, { id: 't-remote', kind: 'session', ref: 'sr' });
    const op = (b: WorkspaceLayout | null) => openTab(b ?? initial, { id: 't-l', kind: 'diff', ref: 'l' });
    const onChange = vi.fn();
    const { client } = makeMockClient();
    const sync = new LayoutSyncClient({ workspaceId: 'ws-1', client, initialRevision: 1, initialLayout: initial, onChange });
    sync.update(op(initial), op);
    expect(sync.applyRemote(2, remote)).toBe(true);
    expect(sync.isDirty).toBe(true);
    expect(JSON.stringify(sync.layout)).toContain('t-remote');
    expect(JSON.stringify(sync.layout)).toContain('t-l');
    expect(onChange).toHaveBeenCalledWith(sync.layout, 2);
    sync.dispose();
  });
});
