import { describe, expect, it, vi } from 'vitest';
import type { FileMatch } from './files';
import { searchWorkspaceFiles } from './filesHttp';
import type { WorkspaceHttpClient } from './workspacesHttp';

describe('searchWorkspaceFiles', () => {
  it('encodes workspaceId and query params and passes through the result', async () => {
    const expected: FileMatch[] = [
      { path: 'src/tax', kind: 'dir' },
      { path: 'src/tax.rs', kind: 'file' },
    ];
    const request = vi.fn().mockResolvedValueOnce(expected);
    const client: WorkspaceHttpClient = {
      request: request as WorkspaceHttpClient['request'],
    };

    const result = await searchWorkspaceFiles(client, 'ws 1/a', { q: 'src/tax', limit: 20 });

    expect(request).toHaveBeenCalledTimes(1);
    expect(request).toHaveBeenCalledWith(
      'GET',
      '/api/workspaces/ws%201%2Fa/files?q=src%2Ftax&limit=20',
    );
    expect(result).toEqual(expected);
  });

  it('omits query string when no query params are provided', async () => {
    const request = vi.fn().mockResolvedValueOnce([]);
    const client: WorkspaceHttpClient = {
      request: request as WorkspaceHttpClient['request'],
    };

    const result = await searchWorkspaceFiles(client, 'ws-1');

    expect(request).toHaveBeenCalledWith('GET', '/api/workspaces/ws-1/files');
    expect(result).toEqual([]);
  });
});
