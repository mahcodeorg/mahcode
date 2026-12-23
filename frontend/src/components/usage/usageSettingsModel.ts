import {
  DEFAULT_USAGE_PREFS,
  type UsageMode,
  type UsagePrefs,
  type UsageProviderId,
  type UsageStatus,
} from '../../api/usage';

export interface UsageSettingsProviderItem {
  id: UsageProviderId;
  label: string;
  status: UsageStatus;
}

export const DEFAULT_PROVIDER_LABELS: Record<UsageProviderId, string> = {
  claude: 'Claude',
  codex: 'Codex',
  antigravity: 'Antigravity',
  'opencode-go': 'OpenCode Go',
};

const KNOWN_PROVIDERS = new Set<UsageProviderId>(DEFAULT_USAGE_PREFS.order);

/**
 * Normalize a provider order list: deduplicate, drop unknown IDs, and append
 * any missing providers in `DEFAULT_USAGE_PREFS.order` order.
 */
export function normalizeOrder(order: readonly string[]): UsageProviderId[] {
  const seen = new Set<UsageProviderId>();
  const out: UsageProviderId[] = [];

  for (const raw of order) {
    const id = raw as UsageProviderId;
    if (!KNOWN_PROVIDERS.has(id) || seen.has(id)) continue;
    seen.add(id);
    out.push(id);
  }

  for (const id of DEFAULT_USAGE_PREFS.order) {
    if (!seen.has(id)) {
      seen.add(id);
      out.push(id);
    }
  }

  return out;
}

/**
 * Move a provider up (`-1`) or down (`1`) within `prefs.order`.
 * Returns a new `UsagePrefs` object; leaves order unchanged at boundaries.
 */
export function moveProvider(
  prefs: UsagePrefs,
  id: UsageProviderId,
  delta: -1 | 1,
): UsagePrefs {
  const order = normalizeOrder(prefs.order);
  const idx = order.indexOf(id);
  const target = idx + delta;
  if (idx < 0 || target < 0 || target >= order.length) {
    return { ...prefs, order };
  }
  const nextOrder = order.slice();
  const current = nextOrder[idx]!;
  nextOrder[idx] = nextOrder[target]!;
  nextOrder[target] = current;
  return { ...prefs, order: nextOrder };
}

/** Toggle a provider's membership in `prefs.hidden`, returning a new `UsagePrefs`. */
export function toggleHidden(prefs: UsagePrefs, id: UsageProviderId): UsagePrefs {
  const isHidden = prefs.hidden.includes(id);
  const hidden = isHidden
    ? prefs.hidden.filter((item) => item !== id)
    : [...prefs.hidden, id];
  return { ...prefs, hidden };
}

/** Set the default usage display mode, returning a new `UsagePrefs`. */
export function setMode(prefs: UsagePrefs, mode: UsageMode): UsagePrefs {
  return { ...prefs, mode };
}

/**
 * Merge `providers` with `DEFAULT_USAGE_PREFS.order` in normalized `prefsOrder`
 * order so missing providers still appear with default labels.
 */
export function resolveSettingsProviders(
  prefsOrder: readonly UsageProviderId[],
  providers: readonly UsageSettingsProviderItem[],
): UsageSettingsProviderItem[] {
  const byId = new Map<UsageProviderId, UsageSettingsProviderItem>(
    providers.map((p) => [p.id, p]),
  );
  return normalizeOrder(prefsOrder).map((id) => {
    const existing = byId.get(id);
    if (existing) return existing;
    return {
      id,
      label: DEFAULT_PROVIDER_LABELS[id],
      status: 'not_configured',
    };
  });
}
