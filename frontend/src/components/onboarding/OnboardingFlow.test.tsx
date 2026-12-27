// @vitest-environment happy-dom

import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ApiClient } from '../../api/http';
import type { ModelInfo } from '../../api/types';
import { OnboardingFlow } from './OnboardingFlow';
import { EMPTY_DRAFT, saveDraft } from './setupModel';

const FREE = 'kilo/nvidia/nemotron-3.5-super-vl:free';
const MODELS: ModelInfo[] = [
  { id: FREE, name: 'Nemotron', provider: 'kilo', status: 'discovered', isActive: false },
];

function createMemoryStorage(): Storage {
  const data = new Map<string, string>();
  return {
    get length() {
      return data.size;
    },
    clear: () => data.clear(),
    getItem: (key) => data.get(key) ?? null,
    key: (index) => [...data.keys()][index] ?? null,
    removeItem: (key) => void data.delete(key),
    setItem: (key, value) => void data.set(key, String(value)),
  };
}

async function flush() {
  for (let i = 0; i < 8; i++) {
    await act(async () => {
      await Promise.resolve();
    });
  }
}

function makeApi(overrides: {
  checkModel?: (model: string) => Promise<{ ok: boolean }>;
  createProject?: (body: { name: string; path?: string }) => Promise<{ project: { id: string; name: string; path: string; created_at: string }; is_git: boolean }>;
  refreshModels?: () => Promise<void>;
}) {
  const request = vi.fn(async (method: string, url: string, body?: unknown) => {
    if (method === 'GET' && url === '/api/onboarding/setup') {
      return {
        engines: [
          { id: 'claude-code', status: 'not_found' },
          { id: 'codex', status: 'not_found' },
          { id: 'antigravity', status: 'not_found' },
        ],
        default_model: FREE,
        utility_model: FREE,
        free_models: [FREE],
      };
    }
    if (method === 'GET' && url === '/api/utility-models') {
      return {
        general: FREE,
        private: null,
        general_off: false,
        free_models: [FREE],
        new_project_bots: 'general',
        new_personal_bots: 'general',
      };
    }
    if (method === 'POST' && url === '/api/onboarding/check-model') {
      const { model } = body as { model: string };
      return overrides.checkModel ? overrides.checkModel(model) : { ok: true };
    }
    if (method === 'POST' && url === '/api/onboarding/project') {
      const req = body as { name: string; path?: string };
      if (overrides.createProject) return overrides.createProject(req);
      return {
        project: { id: `proj-${req.name}`, name: req.name, path: `/tmp/${req.name}`, created_at: '' },
        is_git: false,
      };
    }
    if (method === 'PUT' && url === '/api/onboarding') {
      return { state: 'completed', show: false, has_bots: true };
    }
    return null;
  });
  const client = { request };
  return {
    api: {
      workspaceClient: () => client,
      listModels: vi.fn(async () => MODELS),
      refreshModels: vi.fn(async () => overrides.refreshModels?.()),
    } as unknown as ApiClient,
    client,
  };
}

let storage: Storage;

beforeEach(() => {
  (globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;
  storage = createMemoryStorage();
  vi.stubGlobal('localStorage', storage);
});

afterEach(() => {
  vi.unstubAllGlobals();
  document.body.innerHTML = '';
});

describe('OnboardingFlow', () => {
  it('marks a rejected checkModel HTTP call as failed and re-checks after refreshing models', async () => {
    let attempts = 0;
    const { api } = makeApi({
      checkModel: async () => {
        attempts += 1;
        if (attempts === 1) throw new Error('400 bad request: model not configured');
        return { ok: true };
      },
    });
    saveDraft(storage, 'srv', { ...EMPTY_DRAFT, step: 1, choice: 'free', model: FREE });

    const container = document.createElement('div');
    document.body.appendChild(container);
    const root = createRoot(container);

    try {
      await act(async () => {
        root.render(
          <OnboardingFlow
            api={api}
            serverId="srv"
            createBot={vi.fn()}
            createPersonalBot={vi.fn()}
            onCreated={vi.fn()}
            onSkip={vi.fn()}
          />,
        );
      });
      await flush();

      expect(attempts).toBe(1);
      expect(container.textContent).toContain('It didn’t answer just now.');

      // Go back to step 0 and click "Check again" to refresh models.
      const backBtn = [...container.querySelectorAll('button')].find((b) => b.textContent?.includes('Back'));
      await act(async () => {
        backBtn!.click();
      });
      await flush();

      const refreshBtn = [...container.querySelectorAll('button')].find((b) => b.textContent?.includes('Check again'));
      await act(async () => {
        refreshBtn!.click();
      });
      await flush();

      const continueBtn = [...container.querySelectorAll('button')].find((b) => b.textContent?.includes('Continue'));
      await act(async () => {
        continueBtn!.click();
      });
      await flush();

      expect(attempts).toBe(2);
      expect(container.textContent).not.toContain('It didn’t answer just now.');
    } finally {
      await act(async () => {
        root.unmount();
      });
      container.remove();
    }
  });

  it('creates a new project when the bot name changes after a failed createBot retry', async () => {
    const projectNames: string[] = [];
    const { api } = makeApi({
      createProject: async (req) => {
        projectNames.push(req.name);
        return {
          project: { id: `proj-${projectNames.length}`, name: req.name, path: `/tmp/${req.name}`, created_at: '' },
          is_git: false,
        };
      },
    });
    const createBot = vi
      .fn()
      .mockRejectedValueOnce(new Error('500 failed'))
      .mockResolvedValueOnce({ id: 'bot-1', session_id: 'sess-1' });

    saveDraft(storage, 'srv', {
      ...EMPTY_DRAFT,
      step: 2,
      choice: 'free',
      model: FREE,
      name: 'Alpha',
      folder: 'new',
    });

    const container = document.createElement('div');
    document.body.appendChild(container);
    const root = createRoot(container);

    try {
      await act(async () => {
        root.render(
          <OnboardingFlow
            api={api}
            serverId="srv"
            createBot={createBot}
            createPersonalBot={vi.fn()}
            onCreated={vi.fn()}
            onSkip={vi.fn()}
          />,
        );
      });
      await flush();

      const form = container.querySelector('form')!;
      await act(async () => {
        form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
      });
      await flush();

      expect(projectNames).toEqual(['Alpha']);
      expect(createBot).toHaveBeenCalledTimes(1);
      expect(createBot).toHaveBeenNthCalledWith(1, 'proj-1', expect.objectContaining({ name: 'Alpha' }));

      // Edit the bot name before retrying.
      const nameInput = container.querySelector('input[type="text"], input:not([type])') as HTMLInputElement;
      const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!;
      await act(async () => {
        setter.call(nameInput, 'Beta');
        nameInput.dispatchEvent(new Event('input', { bubbles: true }));
        nameInput.dispatchEvent(new Event('change', { bubbles: true }));
      });
      await flush();

      await act(async () => {
        form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
      });
      await flush();

      expect(projectNames).toEqual(['Alpha', 'Beta']);
      expect(createBot).toHaveBeenCalledTimes(2);
      expect(createBot).toHaveBeenNthCalledWith(2, 'proj-2', expect.objectContaining({ name: 'Beta' }));
    } finally {
      await act(async () => {
        root.unmount();
      });
      container.remove();
    }
  });
});

describe('the suggested free model and Private', () => {
  const ROUTER = 'kilo/kilo-auto/free';

  /** Continues from the utility step and returns what was saved. */
  async function saveUtilities(saved: { private: string | null }) {
    let put: unknown;
    const { api, client } = makeApi({});
    const inner = client.request.getMockImplementation()!;
    const request = client.request as ReturnType<typeof vi.fn<(method: string, url: string, body?: unknown) => Promise<unknown>>>;
    request.mockImplementation(async (method, url, body) => {
      if (url === '/api/utility-models') {
        if (method === 'PUT') put = body;
        return { general: null, private: saved.private, general_off: false, free_models: [ROUTER] };
      }
      const answer = await inner(method, url, body);
      return url === '/api/onboarding/setup' ? { ...(answer as object), free_models: [ROUTER] } : answer;
    });
    // "Use the same model for both" was ticked before the model turned out to record.
    saveDraft(storage, 'srv', { ...EMPTY_DRAFT, step: 1, choice: 'free', same: true });
    const container = document.createElement('div');
    document.body.appendChild(container);
    const root = createRoot(container);
    await act(async () => {
      root.render(
        <OnboardingFlow api={api} serverId="srv" createBot={vi.fn()} createPersonalBot={vi.fn()} onCreated={vi.fn()} onSkip={vi.fn()} />,
      );
    });
    await flush();
    await act(async () => {
      [...container.querySelectorAll('button')].find((b) => b.textContent?.includes('Continue'))!.click();
    });
    await flush();
    await act(async () => root.unmount());
    return put;
  }

  it('suggests the router for General and leaves Private empty', async () => {
    expect(await saveUtilities({ private: null })).toMatchObject({ general: ROUTER, private: null });
  });

  it('clears a router saved for Private earlier', async () => {
    expect(await saveUtilities({ private: ROUTER })).toMatchObject({ general: ROUTER, private: null });
  });
});
