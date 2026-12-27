import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { ModelInfo } from '../../api/types';
import { FREE_PRIVATE_WARNING, isFreeModel, privacyNote, recordsText } from './utilityNotes';
import { sectionModels, suggestions, UtilityPanel } from './UtilityPanel';

const model = (id: string): ModelInfo => ({
  id,
  name: id,
  provider: id.split('/')[0]!,
  status: 'configured',
  isActive: false,
});

const FREE = 'kilo/nvidia/nemotron-3.5-super-vl:free';
const MODELS = [FREE, 'gateway/main', 'deepseek/deepseek-chat', 'claude-code/sonnet', 'opencode-free/x'].map(model);

describe('what each section offers', () => {
  it('keeps recording and CLI models out of private work', () => {
    expect(sectionModels('private', MODELS).map((m) => m.id)).toEqual(['gateway/main', 'deepseek/deepseek-chat']);
    expect(sectionModels('general', MODELS).map((m) => m.id)).toContain(FREE);
    expect(recordsText('opencode/some-model-free')).toBe(true);
    expect(recordsText('opencode-go/deepseek-v4-pro')).toBe(false);
  });

  it('offers no chip for private work when the provider may keep the text', () => {
    const models = [...MODELS, model('kilo/some/paid-model')];
    expect(suggestions('private', models, [FREE])).toEqual(['gateway/main']);
    // It can still be picked, and its note is marked as a warning.
    expect(sectionModels('private', models).map((m) => m.id)).toContain('deepseek/deepseek-chat');
    expect(privacyNote('deepseek/deepseek-chat').keepsText).toBe(true);
    expect(privacyNote('kilo/some/paid-model').keepsText).toBe(true);
    expect(privacyNote('gateway/main').keepsText).toBeUndefined();
    expect(privacyNote('opencode-go/deepseek-v4-pro').keepsText).toBeUndefined();
  });

  it('suggests free models for general work and only your own for private work', () => {
    expect(suggestions('general', MODELS, [FREE])).toContain(FREE);
    expect(suggestions('private', MODELS, [FREE])).toEqual(['gateway/main']);
  });
});

describe('what is said about a provider', () => {
  it('claims nothing about training where the pages say nothing', () => {
    expect(privacyNote('opencode-go/deepseek-v4-pro').text).toContain('do not say whether text is used for training');
    expect(privacyNote('opencode-go/deepseek-v4.1-flash-fast').links).toHaveLength(0);
    expect(privacyNote('deepseek/deepseek-chat').text).toContain('train');
    expect(privacyNote('gateway/main').text).toContain('under its terms');
  });
});

describe('the note’s colour', () => {
  const html = (section: 'general' | 'private') =>
    renderToStaticMarkup(
      createElement(UtilityPanel, { section, value: 'deepseek/deepseek-chat', models: MODELS, onChange: () => undefined }),
    );

  it('warns under Private only', () => {
    expect(html('private')).toContain('text-warn');
    expect(html('general')).not.toContain('text-warn');
  });
});

describe('free models behind a gateway', () => {
  const FREE_IDS = [
    'wirellm/beam-free',
    'wirellm/big-pickle',
    'wirellm/glm-5.3:free',
    'opencode-go/iceman-contributor-free',
    'gateway/free',
  ];
  const models = [...FREE_IDS, 'gateway/main'].map(model);
  const panel = (section: 'general' | 'private', value: string) =>
    renderToStaticMarkup(createElement(UtilityPanel, { section, value, models, onChange: () => undefined }));

  it('are never suggested for Private, but stay selectable', () => {
    expect(suggestions('private', models, [])).toEqual(['gateway/main']);
    expect(sectionModels('private', models).map((m) => m.id)).toEqual([...FREE_IDS, 'gateway/main']);
    expect(FREE_IDS.every(isFreeModel)).toBe(true);
    expect(isFreeModel('gateway/freeform-9')).toBe(false);
    expect(isFreeModel('gateway/main')).toBe(false);
  });

  it('warn once chosen for Private, without claiming that they record', () => {
    for (const id of FREE_IDS) {
      expect(recordsText(id)).toBe(false);
      expect(panel('private', id)).toContain(FREE_PRIVATE_WARNING);
      expect(panel('general', id)).not.toContain(FREE_PRIVATE_WARNING);
    }
    expect(panel('private', 'gateway/main')).not.toContain(FREE_PRIVATE_WARNING);
  });

  it('leaves only the picker when nothing is left to suggest', () => {
    const html = renderToStaticMarkup(
      createElement(UtilityPanel, { section: 'private', value: null, models: FREE_IDS.map(model), onChange: () => undefined }),
    );
    expect(html).not.toContain('Suggested Private models');
    expect(html).toContain('aria-haspopup="listbox"');
  });
});

describe('Kilo’s free router', () => {
  const ids = ['kilo/kilo-auto/free', 'kilo/openrouter/free', 'kilo/upstage/solar-mini-4-5-free', 'kilo/reflection/beam-contributor'];

  it('counts as recording, with or without an effort', () => {
    for (const id of ids) {
      expect(recordsText(id), id).toBe(true);
      expect(recordsText(`${id}#high`), id).toBe(true);
    }
    expect(recordsText('kilo/kilo-auto/balanced')).toBe(false);
  });

  it('says it may rotate between companies that log text', () => {
    const note = privacyNote('kilo/kilo-auto/free');
    expect(note.keepsText).toBe(true);
    expect(note.text).toContain('choice changes');
    expect(note.links).toHaveLength(2);
  });

  it('is not offered for Private', () => {
    const models = ids.map((id) => ({ id, name: id, provider: 'kilo', status: 'discovered', isActive: false }) as ModelInfo);
    expect(sectionModels('private', models)).toEqual([]);
  });
});
