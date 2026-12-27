// Pure rules of the first-launch flow: what can be picked, what each choice
// means for the text of a chat, and what survives a reload.

import type { EngineStatus, OnboardingSetup } from '../../api/onboarding';
import type { ModelInfo } from '../../api/types';
import type { KeyValueStore } from '../../store/servers';
import { isNativeModel } from '../session/ModelPicker';

export type ChoiceId = 'claude-code' | 'codex' | 'antigravity' | 'api' | 'free';

export interface Choice {
  id: ChoiceId;
  title: string;
  status: EngineStatus;
  models: ModelInfo[];
  /** Can be picked: something to run on is known. */
  usable: boolean;
  /** Runnable terminal login command provided by the daemon (full path if off PATH). */
  loginCommand?: string;
}

const TITLES: Record<ChoiceId, string> = {
  'claude-code': 'Claude Code',
  codex: 'Codex',
  antigravity: 'Antigravity',
  api: 'Your API providers',
  free: 'Free models',
};

const isKilo = (id: string) => id.startsWith('kilo/');
const isFree = (id: string, setup: OnboardingSetup) => setup.free_models.includes(id);

/** Models of the person's own providers: not a CLI engine, not the built-in gateway. */
export function apiModels(models: readonly ModelInfo[]): ModelInfo[] {
  return models.filter((m) => isNativeModel(m) && !isKilo(m.id));
}

export function choices(setup: OnboardingSetup, models: readonly ModelInfo[]): Choice[] {
  const engines = setup.engines.map(({ id, status, login_command }): Choice => {
    const own = models.filter((m) => m.id.startsWith(`${id}/`));
    return {
      id,
      title: TITLES[id],
      status,
      models: own,
      usable: (status === 'ready' || status === 'installed') && own.length > 0,
      ...(login_command ? { loginCommand: login_command } : {}),
    };
  });
  const api = apiModels(models);
  const free = models.filter((m) => isFree(m.id, setup));
  return [
    ...engines,
    { id: 'api', title: TITLES.api, status: api.length ? 'ready' : 'not_found', models: api, usable: api.length > 0 },
    { id: 'free', title: TITLES.free, status: free.length ? 'ready' : 'not_found', models: free, usable: free.length > 0 },
  ];
}

/** Something of the person's own that is ready, else installed; free models last. */
export function defaultChoice(all: readonly Choice[]): ChoiceId | null {
  const usable = all.filter((c) => c.usable);
  const own = usable.filter((c) => c.id !== 'free');
  return (own.find((c) => c.status === 'ready') ?? own[0] ?? usable[0])?.id ?? null;
}

export function defaultModelFor(choice: Choice, setup: OnboardingSetup): string | null {
  const has = (id: string) => choice.models.some((m) => m.id === id);
  const preferred: Partial<Record<ChoiceId, string | undefined>> = {
    'claude-code': 'claude-code/sonnet',
    antigravity: [/gemini-helium-medium$/, /gemini.*-medium$/, /-medium$/]
      .map((pattern) => choice.models.find((m) => pattern.test(m.id))?.id)
      .find(Boolean),
    api: setup.default_model ?? undefined,
    free: setup.free_models.find(has),
  };
  const wanted = preferred[choice.id];
  return wanted && has(wanted) ? wanted : (choice.models[0]?.id ?? null);
}

export const EXAMPLES = [
  'Look after this project and help me ship changes.',
  'Keep the docs up to date and answer questions about the code.',
  'Find bugs, explain them, and fix the ones I pick.',
];

export const PERSONAL_EXAMPLES = [
  'Help me plan my week and remind me what matters.',
  'Draft and tidy up the things I write.',
  'Keep notes on what I am learning and quiz me.',
];

/** Folder name the daemon gives a new project (`onboarding::slug`). */
export function folderSlug(name: string): string {
  const slug = name.trim().toLowerCase().replace(/[^\p{L}\p{N}]+/gu, '-').replace(/^-+|-+$/g, '').slice(0, 40);
  return slug || 'project';
}

export interface Draft {
  step: number;
  choice: ChoiceId | null;
  model: string | null;
  /** Utility model picks; absent means untouched, so the saved one shows. */
  general?: string | null;
  private?: string | null;
  /** The Private one follows the General one. */
  same: boolean;
  /** Whether new personal bots use the Private one. */
  personalPrivate: boolean;
  name: string;
  icon: string;
  purpose: string;
  folder: 'new' | 'existing';
  path: string;
  personal: boolean;
  /** The project already made for this folder, so a second try reuses it. */
  project: { key: string; id: string } | null;
}

export const EMPTY_DRAFT: Draft = {
  step: 0,
  choice: null,
  model: null,
  same: false,
  personalPrivate: true,
  name: '',
  icon: 'avatar:200',
  purpose: '',
  folder: 'new',
  path: '',
  personal: false,
  project: null,
};

const key = (serverId: string) => `mahcode.setup.v1.${serverId}`;

export function loadDraft(store: KeyValueStore | null, serverId: string): Draft {
  try {
    const raw = store?.getItem(key(serverId));
    return raw ? { ...EMPTY_DRAFT, ...(JSON.parse(raw) as Partial<Draft>) } : EMPTY_DRAFT;
  } catch {
    return EMPTY_DRAFT;
  }
}

export function saveDraft(store: KeyValueStore | null, serverId: string, draft: Draft | null): void {
  try {
    if (draft) store?.setItem(key(serverId), JSON.stringify(draft));
    else store?.removeItem(key(serverId));
  } catch {
    /* a full or blocked store only loses the reload convenience */
  }
}
