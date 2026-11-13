// Feature toggles for UI that is designed but not shipped yet.
//
// Everything defaults off. A toggle can be switched on for local testing with
// `localStorage.setItem('mahcode.features', '{"automations":true}')`.

import type { KeyValueStore } from '../store/servers';

export interface Features {
  /** Scheduled agent runs ("Automations") in the sidebar primary nav. */
  automations: boolean;
}

export const DEFAULT_FEATURES: Features = { automations: false };

const KEY = 'mahcode.features';

export function loadFeatures(store: KeyValueStore | null): Features {
  try {
    const raw = store?.getItem(KEY);
    if (!raw) return DEFAULT_FEATURES;
    const parsed = JSON.parse(raw) as Partial<Record<keyof Features, unknown>>;
    return { automations: parsed.automations === true };
  } catch {
    return DEFAULT_FEATURES;
  }
}
