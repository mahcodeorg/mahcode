import { describe, expect, it } from 'vitest';
import type { OnboardingSetup } from '../../api/onboarding';
import type { ModelInfo } from '../../api/types';
import {
  EMPTY_DRAFT,
  choices,
  defaultChoice,
  defaultModelFor,
  folderSlug,
  loadDraft,
  saveDraft,
} from './setupModel';
import { privacyNote } from '../utility/utilityNotes';

const FREE = 'kilo/nvidia/nemotron-3.5-super-vl:free';
const model = (id: string): ModelInfo => ({ id, name: id, provider: id.split('/')[0]!, status: 'discovered', isActive: false });
const setup = (claude: 'ready' | 'signed_out', agy: 'installed' | 'not_found'): OnboardingSetup => ({
  engines: [
    { id: 'claude-code', status: claude },
    { id: 'codex', status: 'not_found' },
    { id: 'antigravity', status: agy },
  ],
  default_model: 'kilo/nvidia/nemotron-3-ultra-550b-a55b:free',
  utility_model: null,
  free_models: [FREE],
});
const models = [
  'claude-code/opus',
  'claude-code/sonnet',
  'antigravity/claude-opus-medium',
  'antigravity/gemini-helium-medium',
  FREE,
].map(model);

describe('what a bot can run on', () => {
  it('prefers a ready engine, then an installed one, then the free models', () => {
    expect(defaultChoice(choices(setup('ready', 'installed'), models))).toBe('claude-code');
    expect(defaultChoice(choices(setup('signed_out', 'installed'), models))).toBe('antigravity');
    expect(defaultChoice(choices(setup('signed_out', 'not_found'), models))).toBe('free');
    expect(defaultChoice(choices(setup('signed_out', 'not_found'), []))).toBeNull();
  });

  it('starts each engine on a sensible model', () => {
    const all = choices(setup('ready', 'installed'), models);
    const pick = (id: string) => defaultModelFor(all.find((c) => c.id === id)!, setup('ready', 'installed'));
    expect(pick('claude-code')).toBe('claude-code/sonnet');
    expect(pick('antigravity')).toBe('antigravity/gemini-helium-medium');
    expect(pick('free')).toBe(FREE);
  });

  it('forwards optional login_command from the daemon setup payload', () => {
    const payload = setup('signed_out', 'installed');
    payload.engines[0]!.login_command = '& "C:\\Users\\My User\\.local\\bin\\claude.exe" auth login';
    const all = choices(payload, models);
    expect(all.find((c) => c.id === 'claude-code')?.loginCommand).toBe(
      '& "C:\\Users\\My User\\.local\\bin\\claude.exe" auth login',
    );
    expect(all.find((c) => c.id === 'codex')?.loginCommand).toBeUndefined();
  });
});

describe('where the text goes', () => {
  it('names Kilo and NVIDIA for the suggested free model and links their terms', () => {
    const note = privacyNote(FREE);
    expect(note.text).toContain('Kilo');
    expect(note.text).toContain('NVIDIA');
    expect(note.text).toContain('private or work code');
    expect(note.links).toHaveLength(2);
  });

  it('names the provider of any other model', () => {
    expect(privacyNote('openrouter/some/model').text).toContain('openrouter');
  });
});

describe('draft', () => {
  it('survives a reload and is dropped when done', () => {
    const data = new Map<string, string>();
    const store = {
      getItem: (k: string) => data.get(k) ?? null,
      setItem: (k: string, v: string) => void data.set(k, v),
      removeItem: (k: string) => void data.delete(k),
    };
    saveDraft(store, 'srv', { ...EMPTY_DRAFT, step: 2, name: 'Sam' });
    expect(loadDraft(store, 'srv')).toMatchObject({ step: 2, name: 'Sam' });
    expect(loadDraft(store, 'other')).toEqual(EMPTY_DRAFT);
    saveDraft(store, 'srv', null);
    expect(loadDraft(store, 'srv')).toEqual(EMPTY_DRAFT);
  });

  it('shows the folder name the computer will use', () => {
    expect(folderSlug('  My Bot! ')).toBe('my-bot');
    expect(folderSlug('!!!')).toBe('project');
  });
});
