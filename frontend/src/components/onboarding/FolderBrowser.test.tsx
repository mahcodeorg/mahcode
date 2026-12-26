// @vitest-environment happy-dom

import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { WorkspaceHttpClient } from '../../api/workspacesHttp';
import { FolderBrowser } from './FolderBrowser';

beforeEach(() => {
  (globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;
});

afterEach(() => {
  document.body.innerHTML = '';
});

async function flush() {
  for (let i = 0; i < 6; i++) {
    await act(async () => {
      await Promise.resolve();
    });
  }
}

describe('FolderBrowser', () => {
  it('falls back to home once on initial invalid path, then shows errors on subsequent failures', async () => {
    const request = vi.fn(async (_method: string, url: string) => {
      if (url.includes('path=')) {
        throw new Error('400 bad request: There is no folder there.');
      }
      return {
        path: '/home/dev',
        parent: '/home',
        git: false,
        folders: [{ name: 'secret', path: '/home/dev/secret', git: false }],
        truncated: false,
      };
    });
    const client = { request } as unknown as WorkspaceHttpClient;

    const container = document.createElement('div');
    document.body.appendChild(container);
    const root = createRoot(container);

    try {
      await act(async () => {
        root.render(
          <FolderBrowser
            client={client}
            start="/home/dev/half-typed"
            onPick={vi.fn()}
            onClose={vi.fn()}
          />,
        );
      });
      await flush();

      // First call failed on half-typed path, second call fell back to home.
      expect(request).toHaveBeenCalledTimes(2);
      expect(request).toHaveBeenNthCalledWith(1, 'GET', '/api/onboarding/folders?path=%2Fhome%2Fdev%2Fhalf-typed');
      expect(request).toHaveBeenNthCalledWith(2, 'GET', '/api/onboarding/folders');
      expect(document.body.textContent).toContain('/home/dev');

      // Clicking a folder that fails must NOT loop back to home a second time.
      const btn = [...document.body.querySelectorAll('button')].find((b) => b.textContent?.includes('secret'));
      expect(btn).toBeTruthy();
      await act(async () => {
        btn!.click();
      });
      await flush();

      expect(request).toHaveBeenCalledTimes(3);
      expect(request).toHaveBeenNthCalledWith(3, 'GET', '/api/onboarding/folders?path=%2Fhome%2Fdev%2Fsecret');
      const alert = document.body.querySelector('[role="alert"]');
      expect(alert?.textContent).toContain('There is no folder there.');
    } finally {
      await act(async () => {
        root.unmount();
      });
      container.remove();
    }
  });
});
