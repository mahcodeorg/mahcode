// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ApiClient } from '../../api/http';
import type { MigrationPreviewResponse, SessionRecord } from '../../api/types';
import { useModelSwitch } from './useModelSwitch';

describe('useModelSwitch', () => {
  afterEach(() => {
    document.body.innerHTML = '';
  });

  it('ignores stale confirm() resolution after reset()', async () => {
    let resolveUpdate!: (session: SessionRecord) => void;
    const api = {
      getMigrationPreview: vi.fn(
        async () => ({ required: true, reason: 'provider_change' }) as unknown as MigrationPreviewResponse,
      ),
      updateSession: vi.fn(
        () =>
          new Promise<SessionRecord>((resolve) => {
            resolveUpdate = resolve;
          }),
      ),
    } as unknown as ApiClient;
    const deliver = vi.fn(() => true);
    const onChosen = vi.fn();
    let ctrl!: ReturnType<typeof useModelSwitch>;

    function Harness() {
      ctrl = useModelSwitch({ api, sessionId: 's1', model: 'm2', deliver, onChosen });
      return null;
    }

    const container = document.createElement('div');
    document.body.appendChild(container);
    const root = createRoot(container);

    await act(async () => {
      root.render(<Harness />);
    });
    await act(async () => {
      await ctrl.send('hello', []);
    });
    expect(ctrl.pending?.candidateModel).toBe('m2');

    await act(async () => {
      ctrl.confirm('summarize' as never);
    });
    await act(async () => {
      ctrl.reset();
    });
    await act(async () => {
      resolveUpdate({ id: 's1' } as SessionRecord);
      await Promise.resolve();
    });

    expect(onChosen).not.toHaveBeenCalled();
    expect(deliver).not.toHaveBeenCalled();
    expect(ctrl.pending).toBeNull();

    await act(async () => {
      root.unmount();
    });
  });
});
