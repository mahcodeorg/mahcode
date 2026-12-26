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
  const engines = setup.engines.map(({ id, status }): Choice => {
    const own = models.filter((m) => m.id.startsWith(`${id}/`));
    return {
      id,
      title: TITLES[id],
      status,
      models: own,
      usable: (status === 'ready' || status === 'installed') && own.length > 0,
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

export interface PrivacyNote {
  text: string;
  links: { label: string; href: string }[];
}

export const KILO_TERMS = 'https://kilo.ai/docs/gateway/models-and-providers';
export const NVIDIA_TERMS =
  'https://assets.ngc.nvidia.com/products/api-catalog/legal/NVIDIA%20API%20Trial%20Terms%20of%20Service.pdf';

/** Where the text of a chat goes when `model` works on it. */
export function privacyNote(model: string): PrivacyNote {
  if (model.startsWith('kilo/nvidia/') && model.endsWith(':free')) {
    return {
      text: 'The text of the chats it works on is sent to Kilo and on to NVIDIA. NVIDIA offers this model as a free trial: it records what is sent, may use it to improve its products, and asks you not to send personal or confidential information. For private or work code, choose something else.',
      links: [
        { label: 'What Kilo says', href: KILO_TERMS },
        { label: 'NVIDIA’s trial terms', href: NVIDIA_TERMS },
      ],
    };
  }
  if (isKilo(model)) {
    return {
      text: 'The text of the chats it works on is sent to Kilo and to the company running the model. Free services may record it. For private or work code, choose something else.',
      links: [{ label: 'What Kilo says', href: KILO_TERMS }],
    };
  }
  const provider = model.split('/')[0];
  return { text: `The text of the chats it works on is sent to your “${provider}” provider, under its terms.`, links: [] };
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
  /** `keep` leaves the setting as it is. */
  helper: 'free' | 'other' | 'later' | 'keep' | null;
  otherModel: string | null;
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
  helper: null,
  otherModel: null,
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
