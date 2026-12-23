// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { ModelInfo } from '../../api/types';
import { CreateBotDialog } from './CreateBotDialog';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const MODELS: ModelInfo[] = [
  { id: 'anthropic/claude-sonnet-4', name: 'Claude Sonnet 4', provider: 'anthropic', status: 'discovered', isActive: false },
  { id: 'openai/gpt-5', name: 'GPT-5', provider: 'openai', status: 'discovered', isActive: false },
];

describe('CreateBotDialog', () => {
  it('renders a wider modal using ModelPicker (no select) and AutoCompactSlider with all 3 checkboxes right after Name and checked by default', () => {
    const html = renderToStaticMarkup(
      <CreateBotDialog
        open
        projectLabel="mahcode"
        models={MODELS}
        onSubmit={vi.fn()}
        onCancel={vi.fn()}
      />,
    );

    expect(html).toContain('max-w-2xl');
    expect(html).toContain('id="bot-description-input"');
    expect(html).toContain('placeholder="What is this bot for?"');
    expect(html).toContain('maxLength="160"');
    expect(html).toContain('How the bot behaves.');
    expect(html).not.toContain('<select');
    expect(html).toContain('aria-haspopup="listbox"');
    expect(html).toContain('Default model');
    expect(html).toContain('type="range"');
    expect(html).toContain('min="100000"');
    expect(html).toContain('max="900000"');
    expect(html).toContain('step="50000"');
    expect(html).toContain('300k tokens');
    expect(html).toContain('id="bot-create-auto-compact-idle"');
    expect(html).toContain('Auto-compact after 1 hour of inactivity');
    expect(html).toContain('Create bot');

    // All 3 checkboxes appear in order right after Name and before Description
    const nameAt = html.indexOf('id="bot-name-input"');
    const quotaAt = html.indexOf('id="bot-create-quota-resume"');
    const idleAt = html.indexOf('id="bot-create-auto-compact-idle"');
    const contextAt = html.indexOf('id="bot-create-keep-context"');
    const descriptionAt = html.indexOf('id="bot-description-input"');
    expect(nameAt).toBeGreaterThan(-1);
    expect(quotaAt).toBeGreaterThan(nameAt);
    expect(idleAt).toBeGreaterThan(quotaAt);
    expect(contextAt).toBeGreaterThan(idleAt);
    expect(descriptionAt).toBeGreaterThan(contextAt);

    // All 3 default to checked
    expect(html).toMatch(/id="bot-create-quota-resume"[^>]*checked=""/);
    expect(html).toMatch(/id="bot-create-auto-compact-idle"[^>]*checked=""/);
    expect(html).toMatch(/id="bot-create-keep-context"[^>]*checked=""/);
  });

  it('submits explicit true by default and explicit false when any checkbox is unchecked', async () => {
    const onSubmit = vi.fn();
    const container = document.createElement('div');
    document.body.appendChild(container);
    const root = createRoot(container);

    try {
      await act(async () => {
        root.render(
          <CreateBotDialog
            open
            projectLabel="mahcode"
            models={MODELS}
            onSubmit={onSubmit}
            onCancel={vi.fn()}
          />,
        );
      });

      const nameInput = container.querySelector('#bot-name-input') as HTMLInputElement;
      const quota = container.querySelector('#bot-create-quota-resume') as HTMLInputElement;
      const idle = container.querySelector('#bot-create-auto-compact-idle') as HTMLInputElement;
      const context = container.querySelector('#bot-create-keep-context') as HTMLInputElement;

      expect(quota.checked).toBe(true);
      expect(idle.checked).toBe(true);
      expect(context.checked).toBe(true);

      await act(async () => {
        const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
        setter?.call(nameInput, 'Helper Bot');
        nameInput.dispatchEvent(new Event('input', { bubbles: true }));
      });

      const form = container.querySelector('form') as HTMLFormElement;
      await act(async () => {
        form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
      });

      expect(onSubmit).toHaveBeenLastCalledWith(
        expect.objectContaining({
          name: 'Helper Bot',
          quota_resume_enabled: true,
          auto_compact_on_idle: true,
          context_enabled: true,
        }),
      );

      await act(async () => {
        quota.click();
        idle.click();
        context.click();
      });

      await act(async () => {
        form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
      });

      expect(onSubmit).toHaveBeenLastCalledWith(
        expect.objectContaining({
          name: 'Helper Bot',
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

  it('renders nothing when closed', () => {
    const html = renderToStaticMarkup(
      <CreateBotDialog
        open={false}
        models={MODELS}
        onSubmit={vi.fn()}
        onCancel={vi.fn()}
      />,
    );
    expect(html).toBe('');
  });
  it('offers Keep Bot Context unless the daemon does not support it', () => {
    const render = (contextSupported: boolean) =>
      renderToStaticMarkup(
        <CreateBotDialog
          open
          contextSupported={contextSupported}
          onSubmit={() => undefined}
          onCancel={() => undefined}
        />,
      );
    expect(render(true)).toContain('Keep Bot Context');
    expect(render(false)).not.toContain('Keep Bot Context');
  });

  it('offers Proactive quota-reset reminder unless the daemon does not support it', () => {
    const render = (quotaResumeSupported: boolean) =>
      renderToStaticMarkup(
        <CreateBotDialog
          open
          quotaResumeSupported={quotaResumeSupported}
          onSubmit={() => undefined}
          onCancel={() => undefined}
        />,
      );
    expect(render(true)).toContain('Proactive quota-reset reminder');
    expect(render(true)).toContain('id="bot-create-quota-resume"');
    expect(render(false)).not.toContain('Proactive quota-reset reminder');
  });

});
