import { describe, expect, it } from 'vitest';
import { DEFAULT_USAGE_PREFS, type UsagePrefs } from '../../api/usage';
import {
  moveProvider,
  normalizeOrder,
  resolveSettingsProviders,
  setMode,
  toggleHidden,
} from './usageSettingsModel';

describe('usageSettingsModel', () => {
  it('normalizeOrder deduplicates, drops unknown IDs, and appends missing in default order', () => {
    expect(normalizeOrder(['codex', 'unknown-provider', 'codex', 'claude'])).toEqual([
      'codex',
      'claude',
      'antigravity',
      'opencode-go',
    ]);
    expect(normalizeOrder([])).toEqual(DEFAULT_USAGE_PREFS.order);
  });

  it('moveProvider swaps adjacent items and is a no-op at boundaries without mutating input', () => {
    const prefs: UsagePrefs = {
      mode: 'used',
      hidden: [],
      order: ['claude', 'codex', 'antigravity', 'opencode-go'],
    };

    const movedDown = moveProvider(prefs, 'claude', 1);
    expect(movedDown.order).toEqual(['codex', 'claude', 'antigravity', 'opencode-go']);
    expect(prefs.order).toEqual(['claude', 'codex', 'antigravity', 'opencode-go']);

    const movedUp = moveProvider(prefs, 'opencode-go', -1);
    expect(movedUp.order).toEqual(['claude', 'codex', 'opencode-go', 'antigravity']);

    expect(moveProvider(prefs, 'claude', -1).order).toEqual(prefs.order);
    expect(moveProvider(prefs, 'opencode-go', 1).order).toEqual(prefs.order);
  });

  it('toggleHidden adds and removes providers from hidden without mutating input', () => {
    const prefs: UsagePrefs = { ...DEFAULT_USAGE_PREFS, hidden: ['codex'] };
    const shown = toggleHidden(prefs, 'codex');
    expect(shown.hidden).toEqual([]);
    expect(prefs.hidden).toEqual(['codex']);

    const hidden = toggleHidden(shown, 'claude');
    expect(hidden.hidden).toEqual(['claude']);
  });

  it('setMode updates mode without mutating input', () => {
    const next = setMode(DEFAULT_USAGE_PREFS, 'left');
    expect(next.mode).toBe('left');
    expect(DEFAULT_USAGE_PREFS.mode).toBe('used');
  });

  it('resolveSettingsProviders fills missing providers with default labels and not_configured status', () => {
    const resolved = resolveSettingsProviders(
      ['opencode-go', 'claude', 'codex', 'antigravity'],
      [{ id: 'claude', label: 'Claude', status: 'ok' }],
    );
    expect(resolved).toEqual([
      { id: 'opencode-go', label: 'OpenCode Go', status: 'not_configured' },
      { id: 'claude', label: 'Claude', status: 'ok' },
      { id: 'codex', label: 'Codex', status: 'not_configured' },
      { id: 'antigravity', label: 'Antigravity', status: 'not_configured' },
    ]);
  });
});
