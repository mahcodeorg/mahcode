import { describe, expect, it, vi } from 'vitest';
import { DEFAULT_FEATURES, loadFeatures } from '../../../lib/features';
import { primaryNavItems, visibleNavItems } from './navItems';

const handlers = { onNew: vi.fn(), onSearch: vi.fn(), onAutomations: vi.fn() };

describe('primary nav', () => {
  it('shows New conversation, Search and Automations by default', () => {
    const items = visibleNavItems({ features: DEFAULT_FEATURES, ...handlers });
    expect(items.map((item) => item.label)).toEqual(['New conversation', 'Search', 'Automations']);
    items[2]?.onClick();
    expect(handlers.onAutomations).toHaveBeenCalledOnce();
  });

  it('hides Automations when switched off locally', () => {
    const items = visibleNavItems({ features: { automations: false }, ...handlers });
    expect(items.map((item) => item.id)).toEqual(['new', 'search']);
    expect(primaryNavItems({ features: { automations: false }, ...handlers }).map((item) => item.id)).toContain('automations');
  });
});

describe('loadFeatures', () => {
  const store = (value: string | null) => ({ getItem: () => value, setItem: () => {}, removeItem: () => {} });

  it('defaults Automations on', () => {
    expect(loadFeatures(null)).toEqual({ automations: true });
    expect(loadFeatures(store(null))).toEqual({ automations: true });
    expect(loadFeatures(store('not json'))).toEqual({ automations: true });
    expect(loadFeatures(store('{"automations":"yes"}'))).toEqual({ automations: true });
  });

  it('reads an explicit opt-out', () => {
    expect(loadFeatures(store('{"automations":false}'))).toEqual({ automations: false });
    expect(loadFeatures(store('{"automations":true}'))).toEqual({ automations: true });
  });
});
