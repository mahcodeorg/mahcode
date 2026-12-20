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
});
