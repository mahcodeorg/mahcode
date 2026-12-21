import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { WorkspaceLayout } from '../api/uiState';
import type { WorkspaceHttpClient } from '../api/workspacesHttp';
import { createEmptyLayout } from '../layout/model';
import { cachedLayout, clearLayoutCache, prefetchLayouts, rememberLayout } from './layoutCache';

describe('layoutCache', () => {
  beforeEach(() => clearLayoutCache());

  it('remembers the last layout per workspace', () => {
    const layout = createEmptyLayout();
    expect(cachedLayout('w1')).toBeNull();
    rememberLayout('w1', layout);
    expect(cachedLayout('w1')).toBe(layout);
    expect(cachedLayout(null)).toBeNull();
  });

  it('prefetches only uncached workspaces and skips empty documents', async () => {
    const layout: WorkspaceLayout = createEmptyLayout();
    rememberLayout('cached', layout);
    const request = vi.fn(async (_method: string, path: string) => ({
      revision: 1,
      layout: path.includes('w-empty') ? null : layout,
    }));
    const client = { request } as unknown as WorkspaceHttpClient;
    prefetchLayouts(client, ['cached', 'w-new', 'w-empty']);
    await vi.waitFor(() => expect(cachedLayout('w-new')).toBe(layout));
    expect(request).toHaveBeenCalledTimes(2);
    expect(cachedLayout('w-empty')).toBeNull();
  });
});
