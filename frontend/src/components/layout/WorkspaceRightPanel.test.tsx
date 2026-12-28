// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ApiClient } from '../../api/http';

vi.mock('../review/RightPanel', () => ({
  RightPanel: () => <div data-testid="right-panel" />,
}));

import { WorkspaceRightPanel } from './WorkspaceRightPanel';

describe('WorkspaceRightPanel', () => {
  afterEach(() => {
    document.body.innerHTML = '';
  });

  it('memoizes api.workspaceClient() across parent re-renders with the same api', async () => {
    const workspaceClient = vi.fn(() => ({} as ReturnType<ApiClient['workspaceClient']>));
    const api = { workspaceClient } as unknown as ApiClient;
    const container = document.createElement('div');
    document.body.appendChild(container);
    const root = createRoot(container);

    await act(async () => {
      root.render(
        <WorkspaceRightPanel
          workspaceId="ws-1"
          api={api}
          initialTab="changes"
          onClose={() => undefined}
          focusedSessionId="s1"
        />,
      );
    });
    expect(workspaceClient).toHaveBeenCalledTimes(1);

    await act(async () => {
      root.render(
        <WorkspaceRightPanel
          workspaceId="ws-1"
          api={api}
          initialTab="changes"
          onClose={() => undefined}
          focusedSessionId="s2"
        />,
      );
    });
    expect(workspaceClient).toHaveBeenCalledTimes(1);

    await act(async () => {
      root.unmount();
    });
  });
});
