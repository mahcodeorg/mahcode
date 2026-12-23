// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it, vi } from 'vitest';
import type { ModelInfo } from '../../../api/types';
import { BotSettingsForm, type BotSettingsBot } from './BotSettingsModal';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const baseBot: BotSettingsBot = {
  name: 'Release Manager',
  icon: 'avatar:3',
  instructions: 'Track release readiness across every workspace.',
  compactor_model: null,
  auto_compact_tokens: 200_000,
  auto_compact_on_idle: true,
  context_enabled: true,
  quota_resume_enabled: true,
  keep_recent_turns: 5,
};

const testModels: ModelInfo[] = [
  { id: 'openai/gpt-4.1-mini', name: 'GPT-4.1 Mini', provider: 'openai', status: 'available', isActive: true },
];

describe('BotSettingsModal interactions', () => {
  it('toggles and saves all 3 behavior checkboxes from the General tab', async () => {
    const onSave = vi.fn();
    const container = document.createElement('div');
    document.body.appendChild(container);
    const root = createRoot(container);

    try {
      await act(async () => {
        root.render(
          <BotSettingsForm
            bot={baseBot}
            models={testModels}
            initialTab="general"
            onSave={onSave}
            onClose={() => undefined}
          />,
        );
      });

      const quota = document.body.querySelector('#bot-quota-resume') as HTMLInputElement;
      const idle = document.body.querySelector('#bot-auto-compact-idle') as HTMLInputElement;
      const context = document.body.querySelector('#bot-keep-context') as HTMLInputElement;
      expect(quota.checked).toBe(true);
      expect(idle.checked).toBe(true);
      expect(context.checked).toBe(true);

      await act(async () => {
        quota.click();
        idle.click();
        context.click();
      });

      const form = document.body.querySelector('form') as HTMLFormElement;
      await act(async () => {
        form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
      });

      expect(onSave).toHaveBeenCalledTimes(1);
      expect(onSave).toHaveBeenCalledWith(
        expect.objectContaining({
          quota_resume_enabled: false,
          auto_compact_on_idle: false,
          context_enabled: false,
        }),
      );
    } finally {
      await act(async () => {
        root.unmount();
      });
      container.remove();
    }
  });
});
