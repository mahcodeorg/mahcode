import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { ApiClient } from '../../../api/http';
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
  it('renders all 4 left-nav tabs and defaults to General with Name and Instructions (no Charter, no Compactor prompt)', () => {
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
    expect(html).toContain('>Utility model<');
    expect(html).toContain('>Schedules<');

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

    // Shared tonal SettingsShell framing & colored icon tiles (default taller size)
    expect(html).toContain('role="dialog"');
    expect(html).toContain('sm:h-[max(min(780px,86vh),70vh)]');
    expect(html).toContain('sm:max-w-[1040px]');
    expect(html).toContain('md:w-56');
    expect(html).toContain('rounded-r-full bg-accent');
    expect(html).toContain('bg-sky-500/15');
    expect(html).toContain('bg-violet-500/15');
    expect(html).toContain('bg-lime-500/15');
    expect(html).toContain('bg-emerald-500/15');
    expect(html).toContain('settings-section-enter');
    expect(html).toContain('data-section="general"');
    expect(html).toContain('rounded-2xl bg-fg/[0.028]');
    expect(html).not.toContain('divide-border');
    expect(html).not.toContain('border-dashed');

    // Footer actions
    expect(html).toContain('Cancel');
    expect(html).toContain('Save settings');
  });

  it('edits the description directly under the name on General', () => {
    const html = renderToStaticMarkup(
      <BotSettingsForm
        bot={{ ...baseBot, description: 'Ships builds and changelogs' }}
        models={testModels}
        onSave={() => undefined}
        onClose={() => undefined}
      />,
    );

    expect(html).toContain('value="Ships builds and changelogs"');
    expect(html).toContain('Shown in the sidebar. Instructions control behaviour.');
    const nameAt = html.indexOf('id="bot-settings-name"');
    const descriptionAt = html.indexOf('id="bot-settings-description"');
    expect(descriptionAt).toBeGreaterThan(nameAt);
    expect(html.indexOf('id="bot-settings-instructions"')).toBeGreaterThan(descriptionAt);
  });

  it('opens directly on the Avatar tab with compact preview bar and full-pane categorized BotAvatarPicker', () => {
    const html = renderToStaticMarkup(
      <BotSettingsForm
        bot={baseBot}
        models={testModels}
        initialTab="avatar"
        onSave={() => undefined}
        onClose={() => undefined}
      />,
    );

    expect(html).toContain('Sky Sphere');
    expect(html).toContain('Robot');
    expect(html).toContain('role="tablist"');
    expect(html).toContain('aria-label="Avatar categories"');
    expect(html).toContain('role="radiogroup"');
    expect(html).toContain('aria-label="Bot avatar"');
    expect(html).toContain('h-14 w-14');
    expect(html).toMatch(/aria-checked="true"[^>]*aria-label="Sky Sphere"/);
    expect(html).not.toContain('max-h-72');
    expect(html).not.toContain('id="bot-settings-instructions"');
    expect(html).not.toContain('id="bot-keep-turns"');
    expect(html).not.toMatch(/charter/i);
    expect(html).not.toMatch(/compactor prompt/i);
  });

  it('displays the correct label and category for flat icons and backdrops on the Avatar tab', () => {
    const iconHtml = renderToStaticMarkup(
      <BotSettingsForm
        bot={{ ...baseBot, icon: 'icon:terminal' }}
        models={testModels}
        initialTab="avatar"
        onSave={() => undefined}
        onClose={() => undefined}
      />,
    );
    expect(iconHtml).toContain('Terminal');
    expect(iconHtml).toContain('Flat Icon');

    const backdropHtml = renderToStaticMarkup(
      <BotSettingsForm
        bot={{ ...baseBot, icon: 'backdrop:aurora' }}
        models={testModels}
        initialTab="avatar"
        onSave={() => undefined}
        onClose={() => undefined}
      />,
    );
    expect(backdropHtml).toContain('Aurora');
    expect(backdropHtml).toContain('Backdrop');
  });

  it('opens directly on the Utility model tab with model picker, keep turns, and threshold slider without behavior checkboxes or prompt field', () => {
    const html = renderToStaticMarkup(
      <BotSettingsForm
        bot={{
          ...baseBot,
          compactor_model: 'wirellm/smart',
          auto_compact_tokens: 300_000,
          auto_compact_on_idle: true,
          context_enabled: true,
          quota_resume_enabled: true,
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
    expect(html).not.toContain('A specific model');
    expect(html).toContain('Handoffs and combining use the General model');
    expect(html).toContain('Use default');
    expect(html).toContain('id="bot-keep-turns"');
    expect(html).toContain('value="8"');
    expect(html).toContain('type="range"');
    expect(html).toContain('value="300000"');
    expect(html).toContain('300k tokens');
    expect(html).toContain('Save failed');
    expect(html).toContain('The model that works in the background for this bot');
    expect(html).toContain('Shortening long chats');
    expect(html).toContain('aria-label="Keep recent turns"');
    // The nav names the page as Settings does, not "Compaction".
    expect(html).toContain('Utility model');
    expect(html).not.toContain('>Compaction<');
    // The choice comes before the shortening settings.
    expect(html.indexOf('General or Private')).toBeLessThan(html.indexOf('Shortening long chats'));

    // Behavior checkboxes live in General, not Utility model
    expect(html).not.toContain('id="bot-auto-compact-idle"');
    expect(html).not.toContain('id="bot-keep-context"');
    expect(html).not.toContain('id="bot-quota-resume"');

    // No compactor prompt or charter anywhere
    expect(html).not.toMatch(/compactor prompt/i);
    expect(html).not.toContain('bot-compactor-prompt');
    expect(html).not.toMatch(/charter/i);
  });

  it('offers General and Private cards, with the default model in the selected one', () => {
    const html = renderToStaticMarkup(
      <BotSettingsForm
        bot={baseBot}
        models={testModels}
        initialTab="compaction"
        onSave={() => undefined}
        onClose={() => undefined}
      />,
    );

    expect(html).toContain('General');
    expect(html).toContain('Private');
    expect(html.match(/type="radio"/g)).toHaveLength(2);
    expect(html.match(/aria-haspopup="listbox"/g)).toHaveLength(1);
    expect(html).toContain('Default: …');
    expect(html).not.toContain('Use default');
  });

  it('renders Danger zone with Delete bot on General tab when onDelete is provided and shows explicit confirmation', () => {
    const idleHtml = renderToStaticMarkup(
      <BotSettingsForm
        bot={baseBot}
        models={testModels}
        onSave={() => undefined}
        onDelete={() => undefined}
        onClose={() => undefined}
      />,
    );

    expect(idleHtml).toContain('Danger zone');
    expect(idleHtml).toContain('Delete this bot and its session history. This cannot be undone.');
    expect(idleHtml).toContain('Delete bot');
    expect(idleHtml).not.toContain('Confirm delete');

    const confirmHtml = renderToStaticMarkup(
      <BotSettingsForm
        bot={baseBot}
        models={testModels}
        defaultConfirmDelete
        onSave={() => undefined}
        onDelete={() => undefined}
        onClose={() => undefined}
      />,
    );

    expect(confirmHtml).toContain('aria-label="Confirm bot deletion"');
    expect(confirmHtml).toContain('Permanently delete');
    expect(confirmHtml).toContain('Release Manager');
    expect(confirmHtml).toContain('Confirm delete');
    expect(confirmHtml).toContain('Cancel');

    const otherTabHtml = renderToStaticMarkup(
      <BotSettingsForm
        bot={baseBot}
        models={testModels}
        initialTab="compaction"
        onSave={() => undefined}
        onDelete={() => undefined}
        onClose={() => undefined}
      />,
    );

    expect(otherTabHtml).not.toContain('Danger zone');
    expect(otherTabHtml).not.toContain('Delete bot');
  });
  it('places all 3 behavior checkboxes on General right after Name and before Description', () => {
    const html = renderToStaticMarkup(
      <BotSettingsForm
        bot={{
          ...baseBot,
          auto_compact_on_idle: true,
          context_enabled: true,
          quota_resume_enabled: true,
        }}
        models={testModels}
        initialTab="general"
        onSave={() => undefined}
        onClose={() => undefined}
      />,
    );

    const nameAt = html.indexOf('id="bot-settings-name"');
    const quotaAt = html.indexOf('id="bot-quota-resume"');
    const idleAt = html.indexOf('id="bot-auto-compact-idle"');
    const contextAt = html.indexOf('id="bot-keep-context"');
    const descriptionAt = html.indexOf('id="bot-settings-description"');
    const instructionsAt = html.indexOf('id="bot-settings-instructions"');

    expect(nameAt).toBeGreaterThan(-1);
    expect(quotaAt).toBeGreaterThan(nameAt);
    expect(idleAt).toBeGreaterThan(quotaAt);
    expect(contextAt).toBeGreaterThan(idleAt);
    expect(descriptionAt).toBeGreaterThan(contextAt);
    expect(instructionsAt).toBeGreaterThan(descriptionAt);
    expect(html).not.toContain('>Quota<');
  });

  it('offers Keep Bot Context on General only when the daemon reports the field', () => {
    const render = (context_enabled: boolean | undefined) =>
      renderToStaticMarkup(
        <BotSettingsForm
          bot={{ ...baseBot, context_enabled }}
          models={testModels}
          initialTab="general"
          onSave={() => undefined}
          onClose={() => undefined}
        />,
      );
    expect(render(true)).toMatch(/id="bot-keep-context"[^>]*checked=""/);
    expect(render(false)).toContain('Keep Bot Context');
    expect(render(false)).not.toMatch(/id="bot-keep-context"[^>]*checked/);
    expect(render(undefined)).not.toContain('Keep Bot Context');
  });

  it('offers Proactive quota-reset reminder on General only when the daemon reports the field', () => {
    const render = (quota_resume_enabled: boolean | undefined) =>
      renderToStaticMarkup(
        <BotSettingsForm
          bot={{ ...baseBot, quota_resume_enabled }}
          models={testModels}
          initialTab="general"
          onSave={() => undefined}
          onClose={() => undefined}
        />,
      );
    expect(render(true)).toMatch(/id="bot-quota-resume"[^>]*checked=""/);
    expect(render(false)).toContain('Proactive quota-reset reminder');
    expect(render(false)).not.toMatch(/id="bot-quota-resume"[^>]*checked/);
    expect(render(undefined)).not.toContain('Proactive quota-reset reminder');
  });

  it('opens directly on the Schedules tab with Done footer when clean', () => {
    const dummyApi = {
      listAutomations: async () => [],
    } as unknown as ApiClient;

    const html = renderToStaticMarkup(
      <BotSettingsForm
        bot={baseBot}
        models={testModels}
        api={dummyApi}
        botId="bot-1"
        projectId="p1"
        initialTab="schedules"
        initialSchedules={[]}
        onSave={() => undefined}
        onClose={() => undefined}
      />,
    );

    expect(html).toContain('data-section="schedules"');
    expect(html).toContain('No schedules yet');
    expect(html).toContain('>Done<');
    expect(html).not.toContain('>Save settings<');
  });
});

describe('BotSettingsForm saved compaction values', () => {
  it.each([
    [150_000, 5],
    [250_000, 3],
    [200_000, 5],
  ])('reloads a saved threshold of %i and %i kept turns unchanged', (tokens, turns) => {
    const html = renderToStaticMarkup(
      <BotSettingsForm
        bot={{ ...baseBot, auto_compact_tokens: tokens, keep_recent_turns: turns }}
        models={testModels}
        initialTab="compaction"
        onSave={() => undefined}
        onClose={() => undefined}
      />,
    );
    expect(html).toContain(`value="${tokens}"`);
    expect(html).toContain(`${tokens / 1000}k tokens`);
    expect(html).toMatch(new RegExp(`id="bot-keep-turns"[^>]*value="${turns}"`));
  });
});

describe('Bot Telegram settings', () => {
  const render = (bot: BotSettingsBot) =>
    renderToStaticMarkup(
      <BotSettingsForm bot={bot} models={testModels} initialTab="telegram" onSave={() => undefined} onClose={() => undefined} />,
    );

  it('shows the switches and the avatar emoji as placeholder', () => {
    const html = render({
      ...baseBot,
      telegram_enabled: false,
      telegram_important: false,
      telegram_emoji: '',
      telegram_default_emoji: '🦊',
    });
    expect(html).toContain('id="bot-telegram-enabled"');
    expect(html).toContain('Also message me about important events');
    expect(html).toContain('placeholder="🦊"');
    // Important events need Telegram on.
    expect(html).toMatch(/id="bot-telegram-important"[^>]*disabled/);
  });

  it('is hidden for daemons without the integration', () => {
    const html = render(baseBot);
    expect(html).not.toContain('bot-telegram-enabled');
    expect(html).not.toContain('>Telegram<');
  });
});
