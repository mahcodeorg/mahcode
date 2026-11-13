import { describe, expect, it, vi } from 'vitest';
import { DEFAULT_FEATURES, loadFeatures } from '../../../lib/features';
import { primaryNavItems, visibleNavItems } from './navItems';

const handlers = { onNew: vi.fn(), onSearch: vi.fn(), onAutomations: vi.fn() };

describe('primary nav', () => {
  it('shows New conversation and Search; Automations is hidden by default', () => {
    const items = visibleNavItems({ features: DEFAULT_FEATURES, ...handlers });
    expect(items.map((item) => item.label)).toEqual(['New conversation', 'Search']);
    expect(primaryNavItems({ features: DEFAULT_FEATURES, ...handlers }).map((item) => item.id)).toContain('automations');
  });

  it('shows Automations behind the feature toggle', () => {
    const items = visibleNavItems({ features: { automations: true }, ...handlers });
    expect(items.map((item) => item.id)).toEqual(['new', 'search', 'automations']);
    items[2]?.onClick();
    expect(handlers.onAutomations).toHaveBeenCalledOnce();
  });
});

describe('loadFeatures', () => {
  const store = (value: string | null) => ({ getItem: () => value, setItem: () => {}, removeItem: () => {} });

  it('defaults everything off', () => {
    expect(loadFeatures(null)).toEqual({ automations: false });
    expect(loadFeatures(store(null))).toEqual({ automations: false });
    expect(loadFeatures(store('not json'))).toEqual({ automations: false });
    expect(loadFeatures(store('{"automations":"yes"}'))).toEqual({ automations: false });
  });

  it('reads an explicit opt-in', () => {
    expect(loadFeatures(store('{"automations":true}'))).toEqual({ automations: true });
  });
});
