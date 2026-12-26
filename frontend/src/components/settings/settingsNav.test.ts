import { describe, expect, it } from 'vitest';
import { ALL_SECTIONS, filterNav, isSectionId, parseSettingsHash, settingsHash, stepSection } from './settingsNav';

describe('settingsNav', () => {
  it('has unique section ids, icon tiles, and the expected groups', () => {
    expect(new Set(ALL_SECTIONS.map((s) => s.id)).size).toBe(ALL_SECTIONS.length);
    expect(filterNav('').map((g) => g.heading)).toEqual(['App', 'Agents', 'Integrations', 'Daemon', 'About']);
    for (const section of ALL_SECTIONS) {
      expect(section.icon).toBeDefined();
      expect(section.iconClass.length).toBeGreaterThan(0);
    }
    expect(new Set(ALL_SECTIONS.map((s) => s.iconClass)).size).toBe(ALL_SECTIONS.length);
  });

  it('has a Utility models page right after Models & providers, found by its words', () => {
    const ids = ALL_SECTIONS.map((s) => s.id);
    expect(ids[ids.indexOf('models') + 1]).toBe('utility');
    for (const word of ['utility', 'private', 'handoff', 'compact']) {
      expect(filterNav(word).flatMap((g) => g.sections).map((s) => s.id)).toContain('utility');
    }
    expect(filterNav('handoff').flatMap((g) => g.sections).map((s) => s.id)).not.toContain('models');
  });

  it('round-trips deep links', () => {
    for (const s of ALL_SECTIONS) expect(parseSettingsHash(settingsHash(s.id))).toBe(s.id);
  });

  it('parses hashes: bare settings -> general, unknown section -> general, other -> null', () => {
    expect(parseSettingsHash('#/settings')).toBe('general');
    expect(parseSettingsHash('#/settings/nope')).toBe('general');
    expect(parseSettingsHash('#/automations')).toBeNull();
    expect(parseSettingsHash('')).toBeNull();
    expect(isSectionId('quota')).toBe(true);
    expect(isSectionId('memory')).toBe(false);
    expect(isSectionId('x')).toBe(false);
  });

  it('filters by label and keywords and drops empty groups', () => {
    const groups = filterNav('shortcut');
    expect(groups).toHaveLength(1);
    expect(groups[0]!.sections.map((s) => s.id)).toEqual(['keyboard']);
    expect(filterNav('relay')[0]!.sections[0]!.id).toBe('devices');
    expect(filterNav('zzzz')).toEqual([]);
  });

  it('steps through sections with wraparound', () => {
    expect(stepSection('general', 1)).toBe('appearance');
    expect(stepSection('general', -1)).toBe('about');
    expect(stepSection('about', 1)).toBe('general');
  });
});
