import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { ModelInfo } from '../../api/types';
import { CreateBotDialog } from './CreateBotDialog';

const MODELS: ModelInfo[] = [
  { id: 'anthropic/claude-sonnet-4', name: 'Claude Sonnet 4', provider: 'anthropic', status: 'discovered', isActive: false },
  { id: 'openai/gpt-5', name: 'GPT-5', provider: 'openai', status: 'discovered', isActive: false },
];

describe('CreateBotDialog', () => {
  it('renders a wider modal using ModelPicker (no select) and AutoCompactSlider', () => {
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
