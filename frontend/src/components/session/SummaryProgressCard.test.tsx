import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { SummaryProgressCard } from './SummaryProgressCard';

describe('SummaryProgressCard', () => {
  it('renders the headline, the stage and the purple snake border', () => {
    const html = renderToStaticMarkup(
      <SummaryProgressCard headline="Summarizing with GLM-5…" subline="Summarizing context…" />,
    );
    expect(html).toContain('data-testid="summary-progress-card"');
    expect(html).toContain('Summarizing with GLM-5…');
    expect(html).toContain('Summarizing context…');
    expect(html).toContain('snake-border');
    expect(html).toContain('text-progress');
    expect(html).toContain('aria-live="polite"');
  });

  it('shows the streamed summary text', () => {
    const html = renderToStaticMarkup(
      <SummaryProgressCard headline="Handing off" preview={{ text: 'the summary body', thinking: '' }} />,
    );
    expect(html).toContain('the summary body');
    expect(html).not.toContain('Waiting for model response…');
  });

  it('falls back to the reasoning text until the summary arrives', () => {
    const html = renderToStaticMarkup(
      <SummaryProgressCard headline="Handing off" preview={{ text: '', thinking: 'thinking about it' }} />,
    );
    expect(html).toContain('thinking about it');
    expect(html).toContain('Reasoning…');
  });

  it('waits with a placeholder when nothing arrived yet', () => {
    const html = renderToStaticMarkup(<SummaryProgressCard headline="Handing off" />);
    expect(html).toContain('Waiting for model response…');
  });

  it('switches to the error state and offers a dismiss button', () => {
    const html = renderToStaticMarkup(
      <SummaryProgressCard headline="Handing off" error="provider exploded" onDismiss={() => undefined} />,
    );
    expect(html).toContain('data-testid="summary-progress-card-error"');
    expect(html).toContain('provider exploded');
    expect(html).toContain('Dismiss');
    // No spinning border while the run is over.
    expect(html).not.toContain('snake-border');
  });

  it('renders the cancel button when the run can be stopped', () => {
    const onCancel = vi.fn();
    const html = renderToStaticMarkup(<SummaryProgressCard headline="Migrating" onCancel={onCancel} />);
    expect(html).toContain('Cancel');
  });
});
