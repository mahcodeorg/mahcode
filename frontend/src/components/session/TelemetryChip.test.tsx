import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { contextView } from '../../session/telemetry';
import { TelemetryChip } from './TelemetryChip';

const chip = (used: number | null, window: number | null) =>
  renderToStaticMarkup(
    <TelemetryChip view={contextView(used, window, null)} watchdog={null} compacting={false} open={false} onClick={() => {}} />,
  );

describe('TelemetryChip', () => {
  it('never renders a percentage above 100% and hides the ring', () => {
    const html = chip(1_984_000, 200_000);
    expect(html).not.toContain('%');
    expect(html).not.toContain('<svg');
    expect(html).toContain('context window unknown');
  });

  it('renders ring and percentage for sane usage', () => {
    const html = chip(50_000, 200_000);
    expect(html).toContain('25%');
    expect(html).toContain('<svg');
  });
});
