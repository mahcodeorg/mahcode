// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { BotView } from '../../api/bots';
import type { ModelInfo } from '../../api/types';
import { CreateBotDialog, MAX_BOT_NAME_CHARS, formatForkBotName } from './CreateBotDialog';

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

  it('truncates forked bot names to 48 characters while preserving the (fork) suffix', () => {
    expect(formatForkBotName('Release Manager')).toBe('Release Manager (fork)');
    const long = 'A'.repeat(48);
    const forked = formatForkBotName(long);
    expect(forked.length).toBe(MAX_BOT_NAME_CHARS);
    expect(forked.endsWith(' (fork)')).toBe(true);
  });

  it('pre-populates fields and submits when forking a project bot', async () => {
    const onSubmit = vi.fn();
    const sourceBot = {
      id: 'bot-src',
      kind: 'project',
      project_id: 'proj-1',
      session_id: 'sess-1',
      name: 'Release Bot',
      description: 'Tracks releases',
      icon: 'shield',
      color: 'blue',
      instructions: 'Stay sharp',
      selected_model: 'openai/gpt-5',
      auto_compact_tokens: 250_000,
      auto_compact_on_idle: false,
      context_enabled: false,
      quota_resume_enabled: false,
      keep_recent_turns: 3,
      created_at: 1,
      updated_at: 1,
      status: 'idle',
      unread: false,
      attention: null,
      context_tokens: null,
      managed_session_count: 0,
      schedule_count: 0,
      latest_checkpoint: null,
    } as unknown as BotView;

    const container = document.createElement('div');
    document.body.appendChild(container);
    const root = createRoot(container);

    try {
      await act(async () => {
        root.render(
          <CreateBotDialog
            open
            forkFrom={sourceBot}
            projectLabel="mahcode"
            models={MODELS}
            onSubmit={onSubmit}
            onCancel={vi.fn()}
          />,
        );
      });

      const dialog = container.querySelector('[role="dialog"]')!;
      expect(dialog.getAttribute('aria-label')).toBe('Fork bot');
      expect(container.querySelector('h2')?.textContent).toBe('Fork bot');
      expect(container.querySelector('button[type="submit"]')?.textContent?.trim()).toBe('Fork bot');
      expect((container.querySelector('#bot-name-input') as HTMLInputElement).value).toBe('Release Bot (fork)');
      expect((container.querySelector('#bot-description-input') as HTMLInputElement).value).toBe('Tracks releases');
      expect((container.querySelector('#bot-instructions-input') as HTMLTextAreaElement).value).toBe('Stay sharp');
      expect((container.querySelector('#bot-create-auto-compact-idle') as HTMLInputElement).checked).toBe(false);
      expect((container.querySelector('#bot-create-keep-context') as HTMLInputElement).checked).toBe(false);
      expect((container.querySelector('#bot-create-quota-resume') as HTMLInputElement).checked).toBe(false);

      const form = container.querySelector('form') as HTMLFormElement;
      await act(async () => {
        form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
      });

      expect(onSubmit).toHaveBeenCalledWith({
        name: 'Release Bot (fork)',
        description: 'Tracks releases',
        icon: 'shield',
        color: 'blue',
        instructions: 'Stay sharp',
        model: 'openai/gpt-5',
        auto_compact_tokens: 250_000,
        auto_compact_on_idle: false,
        context_enabled: false,
        quota_resume_enabled: false,
      });
    } finally {
      await act(async () => {
        root.unmount();
      });
      container.remove();
    }
  });

  it('pre-populates personal bot fields and leaves folder null when forking a personal bot', async () => {
    const onSubmit = vi.fn();
    const sourceBot = {
      id: 'bot-p',
      kind: 'personal',
      project_id: 'own-p',
      session_id: 'sess-p',
      name: 'Home Bot',
      description: 'Family helper',
      icon: 'bot',
      color: 'emerald',
      instructions: 'Be helpful',
      selected_model: 'anthropic/claude-sonnet-4',
      auto_compact_tokens: 200_000,
      auto_compact_on_idle: true,
      context_enabled: true,
      quota_resume_enabled: true,
      belongs_to: 'Sam',
      folder: '/home/u/mahcode-bots/home-bot',
      permissions: { files: true, web: false },
      keep_recent_turns: 3,
      created_at: 1,
      updated_at: 1,
      status: 'idle',
      unread: false,
      attention: null,
      context_tokens: null,
      managed_session_count: 0,
      schedule_count: 0,
      latest_checkpoint: null,
    } as unknown as BotView;

    const container = document.createElement('div');
    document.body.appendChild(container);
    const root = createRoot(container);

    try {
      await act(async () => {
        root.render(
          <CreateBotDialog
            open
            forkFrom={sourceBot}
            models={MODELS}
            onSubmit={onSubmit}
            onCancel={vi.fn()}
          />,
        );
      });

      const dialog = container.querySelector('[role="dialog"]')!;
      expect(dialog.getAttribute('aria-label')).toBe('Fork personal bot');
      expect(container.querySelector('h2')?.textContent).toBe('Fork personal bot');
      expect((container.querySelector('#bot-belongs-to') as HTMLInputElement).value).toBe('Sam');

      const form = container.querySelector('form') as HTMLFormElement;
      await act(async () => {
        form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
      });

      const submitted = onSubmit.mock.calls[0]?.[0] as Record<string, unknown>;
      expect(submitted.name).toBe('Home Bot (fork)');
      expect(submitted.belongs_to).toBe('Sam');
      expect(submitted.permissions).toEqual({ files: true, web: false });
      expect(submitted.folder).toBeUndefined();
    } finally {
      await act(async () => {
        root.unmount();
      });
      container.remove();
    }
  });
});
