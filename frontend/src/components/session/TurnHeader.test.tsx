import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TurnHeader } from './TurnHeader';

describe('TurnHeader', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(20_000);
  });
  afterEach(() => vi.useRealTimers());

  it('renders live elapsed time for a running turn', () => {
    const html = renderToStaticMarkup(
      <TurnHeader
        status="running"
        startedAt={4_000}
        durationMs={16_000}
        expanded
        canToggle={false}
        onToggle={() => {}}
      />,
    );
    expect(html).toContain('Working for 16s');
    expect(html).toContain('tabular-nums');
    expect(html).toContain('text-faint');
    expect(html).not.toContain('aria-expanded');
  });

  it('renders a toggleable button with rotating chevron for a completed turn', () => {
    const collapsed = renderToStaticMarkup(
      <TurnHeader
        status="completed"
        startedAt={1_000}
        durationMs={4_000}
        expanded={false}
        canToggle
        onToggle={() => {}}
      />,
    );
    expect(collapsed).toContain('Worked for 4s');
    expect(collapsed).toContain('aria-expanded="false"');
    expect(collapsed).not.toContain('rotate-90');

    const expanded = renderToStaticMarkup(
      <TurnHeader
        status="completed"
        startedAt={1_000}
        durationMs={4_000}
        expanded
        canToggle
        onToggle={() => {}}
      />,
    );
    expect(expanded).toContain('aria-expanded="true"');
    expect(expanded).toContain('rotate-90');
  });

  it('renders interrupted and failed states with appropriate labels and red tint', () => {
    const interrupted = renderToStaticMarkup(
      <TurnHeader
        status="interrupted"
        startedAt={1_000}
        durationMs={12_000}
        expanded={false}
        canToggle
        onToggle={() => {}}
      />,
    );
    expect(interrupted).toContain('Interrupted after 12s');

    const failed = renderToStaticMarkup(
      <TurnHeader
        status="failed"
        startedAt={1_000}
        durationMs={3_000}
        expanded={false}
        canToggle
        onToggle={() => {}}
      />,
    );
    expect(failed).toContain('Failed after 3s');
    expect(failed).toContain('text-danger');
  });
});
