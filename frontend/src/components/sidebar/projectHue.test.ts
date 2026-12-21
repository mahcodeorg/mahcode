import { describe, expect, it } from 'vitest';
import { PROJECT_HUE_COUNT, projectHueIndex, projectInitial } from './projectHue';

describe('projectHueIndex', () => {
  it('is stable and inside the palette', () => {
    for (const id of ['p1', 'mahcode', 'a-very-long-project-id-0123456789', '']) {
      const hue = projectHueIndex(id);
      expect(hue).toBe(projectHueIndex(id));
      expect(Number.isInteger(hue)).toBe(true);
      expect(hue).toBeGreaterThanOrEqual(0);
      expect(hue).toBeLessThan(PROJECT_HUE_COUNT);
    }
  });

  it('spreads different projects over several hues', () => {
    const hues = new Set(Array.from({ length: 40 }, (_, i) => projectHueIndex(`project-${i}`)));
    expect(hues.size).toBeGreaterThanOrEqual(5);
  });
});

describe('projectInitial', () => {
  it('uppercases the first letter or digit', () => {
    expect(projectInitial('mahcode')).toBe('M');
    expect(projectInitial('  ~/repo')).toBe('R');
    expect(projectInitial('3d-engine')).toBe('3');
    expect(projectInitial('Élan')).toBe('É');
  });

  it('falls back to # for symbol-only names', () => {
    expect(projectInitial('---')).toBe('#');
    expect(projectInitial('')).toBe('#');
  });
});
