// @vitest-environment happy-dom
import { act } from 'react';
import { describe, expect, it, vi } from 'vitest';
import type { ApiClient } from '../../api/http';
import { UtilityModelsSection } from '../settings/sections/UtilityModelsSection';
import { UtilityPanel } from './UtilityPanel';
import { click, MODELS, mount, SAVED } from './utilityTestHarness';

const panel = (props: Partial<Parameters<typeof UtilityPanel>[0]> = {}) => (
  <UtilityPanel section="private" value={null} models={MODELS} onChange={() => undefined} {...props} />
);
const tone = (host: ParentNode) => host.querySelector('[data-tone]')?.getAttribute('data-tone');

describe('a utility model panel', () => {
  it('says what happens only while no model is chosen', async () => {
    const waiting = await mount(panel({ waiting: true }));
    expect(tone(waiting.host)).toBe('waiting');
    expect(waiting.host.textContent).toContain('Private work waits');
    await waiting.done();

    const calm = await mount(panel({ section: 'general', standIn: 'Own Model' }));
    expect(tone(calm.host)).toBe('calm');
    await calm.done();

    for (const props of [{ value: 'gateway/own' }, { loading: true }]) {
      const view = await mount(panel(props));
      expect(view.host.textContent).not.toContain('Private work waits');
      expect(view.host.textContent).toContain('Never uses General');
      await view.done();
    }
  });

  it('clears the chosen model and takes a suggestion', async () => {
    const onChange = vi.fn();
    const view = await mount(panel({ value: 'gateway/own', onChange }));
    await click(view.host.querySelector('[aria-label="Clear Private model"]')!);
    expect(onChange).toHaveBeenLastCalledWith(null);
    const chips = view.host.querySelector('[aria-label="Suggested Private models"]')!;
    await click([...chips.querySelectorAll('button')].find((b) => b.textContent?.includes('WireLLM Main'))!);
    expect(onChange).toHaveBeenLastCalledWith('wirellm/main');
    await view.done();
  });

  it('keeps every icon out of what a screen reader hears', async () => {
    const view = await mount(panel({ value: 'gateway/own' }));
    const icons = [...view.host.querySelectorAll('svg')];
    expect(icons.length).toBeGreaterThan(0);
    expect(icons.every((svg) => svg.closest('[aria-hidden="true"]'))).toBe(true);
    await view.done();
  });
});

describe('the defaults for new bots', () => {
  it('is a two-option switch that saves the picked section', async () => {
    const request = vi.fn(async () => SAVED);
    const api = { workspaceClient: () => ({ request }) } as unknown as ApiClient;
    const view = await mount(<UtilityModelsSection api={api} models={MODELS} />);
    await act(async () => undefined);
    const group = view.host.querySelector('[role="radiogroup"][aria-label="New personal bots use"]')!;
    const [general, secret] = [...group.querySelectorAll('input')];
    expect(general!.checked).toBe(true);
    await click(secret!);
    expect(JSON.stringify(request.mock.calls.at(-1))).toContain('new_personal_bots');
    expect(JSON.stringify(request.mock.calls.at(-1))).toContain('private');
    await view.done();
  });
});
