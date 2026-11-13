// Feature toggles for UI that can be switched off locally.
//
// Shipped features default on. A toggle can be switched off with
// `localStorage.setItem('mahcode.features', '{"automations":false}')`.

import type { KeyValueStore } from '../store/servers';

export interface Features {
  /** Scheduled agent runs ("Automations") in the sidebar primary nav. */
  automations: boolean;
}

export const DEFAULT_FEATURES: Features = { automations: true };

const KEY = 'mahcode.features';

export function loadFeatures(store: KeyValueStore | null): Features {
  try {
    const raw = store?.getItem(KEY);
    if (!raw) return DEFAULT_FEATURES;
    const parsed = JSON.parse(raw) as Partial<Record<keyof Features, unknown>>;
    return { automations: typeof parsed.automations === 'boolean' ? parsed.automations : DEFAULT_FEATURES.automations };
  } catch {
    return DEFAULT_FEATURES;
  }
}
