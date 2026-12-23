import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import {
  AUTO_COMPACT_MAX,
  AUTO_COMPACT_MIN,
  AUTO_COMPACT_STEP,
  AutoCompactSlider,
  snapAutoCompactTokens,
} from './AutoCompactSlider';

describe('AutoCompactSlider', () => {
  it('renders a range input from 100k to 900k with step 50k and labels', () => {
    const html = renderToStaticMarkup(
      <AutoCompactSlider id="test-slider" value={300_000} onChange={vi.fn()} />,
    );

    expect(html).toContain('type="range"');
    expect(html).toContain(`min="${AUTO_COMPACT_MIN}"`);
    expect(html).toContain(`max="${AUTO_COMPACT_MAX}"`);
    expect(html).toContain(`step="${AUTO_COMPACT_STEP}"`);
    expect(html).toContain('value="300000"');
    expect(html).toContain('300k tokens');
    expect(html).toContain('>100k<');
    expect(html).toContain('>900k<');
    expect(html).toContain('for="test-slider"');
  });

  it('snaps and clamps out-of-range and off-grid values safely', () => {
    expect(snapAutoCompactTokens(null)).toBe(300_000);
    expect(snapAutoCompactTokens(0)).toBe(300_000);
    expect(snapAutoCompactTokens(50_000)).toBe(100_000);
    expect(snapAutoCompactTokens(1_500_000)).toBe(900_000);
    expect(snapAutoCompactTokens(280_000)).toBe(300_000);
    expect(snapAutoCompactTokens(260_000)).toBe(250_000);
  });

  it.each([150_000, 250_000])('selects and displays %i exactly', (tokens) => {
    expect(AUTO_COMPACT_STEP).toBe(50_000);
    expect(snapAutoCompactTokens(tokens)).toBe(tokens);
    const html = renderToStaticMarkup(<AutoCompactSlider value={tokens} onChange={vi.fn()} />);
    expect(html).toContain(`value="${tokens}"`);
    expect(html).toContain(`${tokens / 1000}k tokens`);
    expect(html).not.toContain('slider:');
  });

  it('displays raw off-grid values alongside the clamped slider position without crashing', () => {
    const html = renderToStaticMarkup(
      <AutoCompactSlider value={1_200_000} onChange={vi.fn()} />,
    );
    expect(html).toContain('value="900000"');
    expect(html).toContain('1.2M tokens');
    expect(html).toContain('slider: 900k');

    const lowHtml = renderToStaticMarkup(
      <AutoCompactSlider value={50_000} onChange={vi.fn()} />,
    );
    expect(lowHtml).toContain('value="100000"');
    expect(lowHtml).toContain('50k tokens');
    expect(lowHtml).toContain('slider: 100k');
  });
});
