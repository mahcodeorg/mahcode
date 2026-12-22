import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { ModelInfo } from '../../../api/types';
import { BotSettingsForm, type BotSettingsBot } from './BotSettingsModal';

const baseBot: BotSettingsBot = {
  name: 'Release Manager',
  icon: 'avatar:3',
  instructions: 'Track release readiness across every workspace.',
  compactor_model: null,
  auto_compact_tokens: 200_000,
  auto_compact_on_idle: false,
  keep_recent_turns: 5,
};

const testModels: ModelInfo[] = [
  { id: 'openai/gpt-4.1-mini', name: 'GPT-4.1 Mini', provider: 'openai', status: 'available', isActive: true },
  { id: 'wirellm/smart', name: 'WireLLM Smart', provider: 'wirellm', status: 'configured', isActive: true },
];

describe('BotSettingsModal (BotSettingsForm)', () => {
  it('renders all 3 left-nav tabs and defaults to General with Name and Instructions (no Charter, no Compactor prompt)', () => {
    const html = renderToStaticMarkup(
      <BotSettingsForm
        bot={baseBot}
        models={testModels}
        onSave={() => undefined}
        onClose={() => undefined}
      />,
    );

    expect(html).toContain('Bot settings');
    expect(html).toContain('aria-label="Bot settings sections"');
    expect(html).toContain('>General<');
    expect(html).toContain('>Avatar<');
    expect(html).toContain('>Compaction<');

    // General tab fields
    expect(html).toContain('id="bot-settings-name"');
    expect(html).toContain('value="Release Manager"');
    expect(html).toContain('id="bot-settings-instructions"');
    expect(html).toContain('Instructions');
    expect(html).toContain('Track release readiness across every workspace.');
    expect(html).toContain('Permanent instructions included in this bot&#x27;s context.');

    // Removed terms
    expect(html).not.toMatch(/charter/i);
    expect(html).not.toMatch(/compactor prompt/i);
    expect(html).not.toContain('bot-compactor-prompt');

    // Footer actions
    expect(html).toContain('Cancel');
    expect(html).toContain('Save settings');
  });

  it('opens directly on the Avatar tab with live preview and BotAvatarPicker', () => {
    const html = renderToStaticMarkup(
      <BotSettingsForm
        bot={baseBot}
        models={testModels}
        initialTab="avatar"
        onSave={() => undefined}
        onClose={() => undefined}
      />,
    );

    expect(html).toContain('Avatar #4 of 200');
    expect(html).toContain('role="radiogroup"');
    expect(html).toContain('aria-label="Bot avatar"');
    expect(html).toContain('#4 / 200');
    expect(html).not.toContain('id="bot-settings-instructions"');
    expect(html).not.toContain('id="bot-keep-turns"');
    expect(html).not.toMatch(/charter/i);
    expect(html).not.toMatch(/compactor prompt/i);
  });

  it('opens directly on the Compaction tab with model picker, keep turns, threshold slider, and 1h idle checkbox without prompt field', () => {
    const html = renderToStaticMarkup(
      <BotSettingsForm
        bot={{
          ...baseBot,
          compactor_model: 'wirellm/smart',
          auto_compact_tokens: 300_000,
          auto_compact_on_idle: true,
          keep_recent_turns: 8,
        }}
        models={testModels}
        initialTab="compaction"
        error="Save failed"
        onSave={() => undefined}
        onClose={() => undefined}
      />,
    );

    expect(html).toContain('WireLLM Smart');
    expect(html).toContain('aria-haspopup="listbox"');
    expect(html).toContain('>Clear<');
    expect(html).toContain('global utility model');
    expect(html).toContain('id="bot-keep-turns"');
    expect(html).toContain('value="8"');
    expect(html).toContain('type="range"');
    expect(html).toContain('value="300000"');
    expect(html).toContain('300k tokens');
    expect(html).toMatch(/id="bot-auto-compact-idle"[^>]*checked=""/);
    expect(html).toContain('Auto-compact after 1 hour of inactivity');
    expect(html).toContain('Save failed');

    // No compactor prompt or charter anywhere
    expect(html).not.toMatch(/compactor prompt/i);
    expect(html).not.toContain('bot-compactor-prompt');
    expect(html).not.toMatch(/charter/i);
  });

  it('omits Clear button on Compaction tab when compactor_model is null', () => {
    const html = renderToStaticMarkup(
      <BotSettingsForm
        bot={baseBot}
        models={testModels}
        initialTab="compaction"
        onSave={() => undefined}
        onClose={() => undefined}
      />,
    );

    expect(html).toContain('Default model');
    expect(html).not.toContain('>Clear<');
    expect(html).not.toContain('<select');
  });
});
