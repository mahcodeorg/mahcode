import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { ModelInfo } from '../../api/types';
import { privacyNote, recordsText } from './utilityNotes';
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
