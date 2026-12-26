// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import type { BotView } from '../../api/bots';
import { button, click, fakeApi, MODELS, mount, radio, submit, type } from '../utility/utilityTestHarness';
import { CreateBotDialog } from './CreateBotDialog';

const source = {
  name: 'Source',
  icon: 'avatar:3',
  color: 'purple',
  instructions: '',
  utility: 'general',
  compactor_model: 'gateway/own',
  auto_compact_tokens: 200_000,
  auto_compact_on_idle: true,
  keep_recent_turns: 5,
} as unknown as BotView;

async function open(forkFrom?: BotView) {
  const onSubmit = vi.fn();
  const view = await mount(
    <CreateBotDialog open projectLabel="demo" models={MODELS} api={fakeApi()} forkFrom={forkFrom} onSubmit={onSubmit} onCancel={vi.fn()} />,
  );
  if (!forkFrom) await type(view.host.querySelector('#bot-name-input') as HTMLInputElement, 'Helper');
  const sent = async () => {
    await submit(view.host);
    return onSubmit.mock.lastCall![0];
  };
  return { ...view, sent };
}

describe('the utility model of a new bot', () => {
  it('shows the two cards with the default and sends nothing untouched', async () => {
    const view = await open();
    expect(view.host.querySelectorAll('input[type="radio"]')).toHaveLength(2);
    expect(view.host.textContent).toContain('Default: WireLLM Main');
    const request = await view.sent();
    expect(request).not.toHaveProperty('utility');
    expect(request).not.toHaveProperty('compactor_model');
    await view.done();
  });

  it('sends the picked section', async () => {
    const view = await open();
    await click(radio(view.host, 'private'));
    expect(await view.sent()).toMatchObject({ utility: 'private' });
    await view.done();
  });

  it('lets a fork keep its source’s own model, or clears it', async () => {
    const view = await open(source);
    expect(view.host.textContent).toContain('Own Model');
    expect(await view.sent()).not.toHaveProperty('compactor_model');
    await click(button(view.host, 'Use default')!);
    expect(await view.sent()).toMatchObject({ compactor_model: '' });
    await view.done();
  });

  it('does not carry a fork’s General model over to Private', async () => {
    const view = await open(source);
    await click(radio(view.host, 'private'));
    expect(await view.sent()).toMatchObject({ utility: 'private', compactor_model: '' });
    await view.done();
  });
});
