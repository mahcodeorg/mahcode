import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { MODELS } from '../utility/utilityTestHarness';
import { FACT_LABELS, SECTION_FACTS, UTILITY_INTRO, WHY_CLOSE } from '../utility/utilityText';
import { UtilityStep } from './UtilityStep';

const noop = () => undefined;

const html = (defaultModel: string | null = null) =>
  renderToStaticMarkup(
    <UtilityStep
      general={null}
      privateModel={null}
      same={false}
      personalPrivate={false}
      defaultModel={defaultModel}
      free={[]}
      models={MODELS}
      check={() => undefined}
      onGeneral={noop}
      onPrivate={noop}
      onSame={noop}
      onPersonalPrivate={noop}
    />,
  );

describe('the utility models step', () => {
  it('says what it is and why it matters before the two panels', () => {
    const page = html();
    const order = [UTILITY_INTRO, 'Why it matters', WHY_CLOSE, '>General</h3>', '>Private</h3>'];
    const at = order.map((text) => page.indexOf(text.replaceAll('’', '’')));
    expect(at.every((i) => i >= 0)).toBe(true);
    expect([...at].sort((a, b) => a - b)).toEqual(at);
    expect(page).toContain('Use the same model for both');
  });

  it('explains both panels in the same order', () => {
    const [, general, secret] = html().split(/<h3 /);
    for (const panel of [general!, secret!]) {
      const at = Object.values(FACT_LABELS).map((label) => panel.indexOf(`>${label}</dt>`));
      expect(at.every((i) => i >= 0)).toBe(true);
      expect([...at].sort((a, b) => a - b)).toEqual(at);
    }
    expect(general).toContain(SECTION_FACTS.general.pickFor);
    expect(secret).toContain(SECTION_FACTS.private.pickFor);
    expect(secret).toContain('It never goes to the General model.');
  });

  it('names the default model that does General work while empty', () => {
    expect(html('wirellm/main')).toContain('Your default model WireLLM Main does this work.');
    expect(html()).toContain('Until you choose, long chats of General bots');
  });
});
