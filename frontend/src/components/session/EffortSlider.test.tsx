import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { EffortSlider, stepAt } from './EffortSlider';

describe('EffortSlider', () => {
  it('snaps a pointer position to the nearest stop', () => {
    expect(stepAt(0, 0, 300, 4)).toBe(0);
    expect(stepAt(95, 0, 300, 4)).toBe(1);
    expect(stepAt(210, 0, 300, 4)).toBe(2);
    expect(stepAt(999, 0, 300, 4)).toBe(3);
    expect(stepAt(50, 0, 300, 1)).toBe(0);
  });

  it('exposes the current effort as an accessible slider', () => {
    const html = renderToStaticMarkup(<EffortSlider efforts={['low', 'medium', 'high']} value="medium" onChange={() => {}} />);
    expect(html).toContain('role="slider"');
    expect(html).toContain('aria-valuenow="1"');
    expect(html).toContain('aria-valuemax="2"');
    expect(html).toContain('Med');
  });

  it('shows Default without a thumb when no effort is set', () => {
    const html = renderToStaticMarkup(<EffortSlider efforts={['low', 'medium', 'high']} value={null} onChange={() => {}} />);
    expect(html).toContain('Default');
    expect(html).not.toContain('data-thumb');
    expect(html).not.toContain('>Low<');
  });
});
