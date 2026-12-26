// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import * as openSettings from '../../../lib/openSettings';
import { button, click, fakeApi, MODELS, mount, radio, SAVED, submit, type } from '../../utility/utilityTestHarness';
import { BotSettingsForm, type BotSettingsBot } from './BotSettingsModal';

const bot: BotSettingsBot = {
  name: 'Release Manager',
  icon: 'avatar:3',
  instructions: '',
  compactor_model: null,
  utility: 'general',
  auto_compact_tokens: 200_000,
  auto_compact_on_idle: true,
  context_enabled: true,
  quota_resume_enabled: true,
  keep_recent_turns: 5,
};

async function open(patch: Partial<BotSettingsBot> = {}, saved = SAVED) {
  const onSave = vi.fn();
  const onClose = vi.fn();
  const view = await mount(
    <BotSettingsForm bot={{ ...bot, ...patch }} models={MODELS} api={fakeApi(saved)} initialTab="compaction" onSave={onSave} onClose={onClose} />,
  );
  // The settings shell portals into the body.
  return { ...view, host: document.body, onSave, onClose };
}

const card = (host: ParentNode, name: string) => host.querySelector(`[data-card="${name}"]`)!;

describe('a bot’s utility model', () => {
  it('selects exactly one card and names the default in it', async () => {
    const view = await open();
    expect(radio(view.host, 'general').checked).toBe(true);
    expect(radio(view.host, 'private').checked).toBe(false);
    expect(card(view.host, 'general').textContent).toContain('Default: WireLLM Main');
    expect(card(view.host, 'private').querySelector('[aria-haspopup="listbox"]')).toBeNull();
    await view.done();
  });

  it('shows an own model in its card and does not save what was not changed', async () => {
    const view = await open({ compactor_model: 'gateway/own' });
    expect(card(view.host, 'general').textContent).toContain('Own Model');
    expect(card(view.host, 'general').textContent).toContain('Handoffs and combining use the General model');
    expect(button(view.host, 'Save settings')!.disabled).toBe(true);
    await view.done();
  });

  it('sends neither the own model nor the section when only something else changed', async () => {
    const view = await open({ compactor_model: 'gateway/own' });
    await type(view.host.querySelector('#bot-keep-turns') as HTMLInputElement, '7');
    await submit(view.host);
    const patch = view.onSave.mock.calls[0]![0];
    expect(patch.keep_recent_turns).toBe(7);
    expect(patch).not.toHaveProperty('compactor_model');
    expect(patch).not.toHaveProperty('utility');
    await view.done();
  });

  it('starts the other card at its default, so no General model carries over', async () => {
    const view = await open({ compactor_model: 'gateway/own' });
    await click(radio(view.host, 'private'));
    expect(card(view.host, 'private').textContent).toContain('Default: not set');
    expect(card(view.host, 'private').textContent).toContain('notes and shortening wait');
    await submit(view.host);
    expect(view.onSave.mock.calls[0]![0]).toMatchObject({ utility: 'private', compactor_model: null });
    await view.done();
  });

  it('keeps the saved own model when coming back to its card', async () => {
    const view = await open({ compactor_model: 'gateway/own' });
    await click(radio(view.host, 'private'));
    await click(radio(view.host, 'general'));
    expect(card(view.host, 'general').textContent).toContain('Own Model');
    expect(button(view.host, 'Save settings')!.disabled).toBe(true);
    await view.done();
  });

  it('goes back to the default', async () => {
    const view = await open({ compactor_model: 'gateway/own' });
    await click(button(view.host, 'Use default')!);
    await submit(view.host);
    expect(view.onSave.mock.calls[0]![0]).toMatchObject({ compactor_model: null });
    await view.done();
  });

  it('sets an own model from the picker, without offering recording models to Private', async () => {
    const view = await open({ utility: 'private' });
    await click(view.host.querySelector('[data-card="private"] [aria-haspopup="listbox"]')!);
    const offered = () => [...document.querySelectorAll('[role="option"]')];
    expect(offered().length).toBeGreaterThan(0);
    expect(document.body.textContent).not.toContain('Recording Free');
    const own = offered().find((option) => option.textContent?.includes('Own Model'));
    if (own) await click(own);
    await submit(view.host);
    expect(view.onSave.mock.calls[0]![0]).toMatchObject({ compactor_model: 'gateway/own' });
    await view.done();
  });

  it('still shows a recording model a Private bot already has, with a warning', async () => {
    const view = await open({ utility: 'private', compactor_model: 'kilo/x/y:free' });
    expect(card(view.host, 'private').textContent).toContain('Recording Free');
    expect(card(view.host, 'private').textContent).toContain('records what it is sent');
    await view.done();
  });

  it('warns when a Private bot would use a free model behind a gateway, its own or the default', async () => {
    for (const [patch, saved] of [
      [{ utility: 'private', compactor_model: 'wirellm/big-pickle' }, SAVED],
      [{ utility: 'private' }, { ...SAVED, private: 'wirellm/beam-free' }],
    ] as const) {
      const view = await open(patch, saved);
      expect(card(view.host, 'private').textContent).toContain('may record text');
      await view.done();
    }
  });

  it('links to the Utility models page when work waits', async () => {
    const spy = vi.spyOn(openSettings, 'openSettingsSection').mockImplementation(() => undefined);
    const view = await open({ utility: 'private' });
    await click(button(view.host, 'Choose one in Settings')!);
    expect(view.onClose).toHaveBeenCalled();
    expect(spy).toHaveBeenCalledWith('utility');
    spy.mockRestore();
    await view.done();
  });
});
