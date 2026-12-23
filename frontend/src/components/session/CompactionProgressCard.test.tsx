import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { CompactionProgressCard } from './CompactionProgressCard';

describe('CompactionProgressCard', () => {
  it('shows the streamed checkpoint text and the elapsed time', () => {
    const html = renderToStaticMarkup(
      <CompactionProgressCard preview={{ text: 'checkpoint so far', thinking: '' }} startedAt={Date.now() - 5000} />,
    );
    expect(html).toContain('data-testid="compaction-progress-card"');
    expect(html).toContain('checkpoint so far');
    expect(html).toContain('tabular-nums text-faint');
    expect(html).not.toContain('Waiting for model response…');
  });

  it('shows the reasoning while no text has arrived', () => {
    const html = renderToStaticMarkup(
      <CompactionProgressCard preview={{ text: '', thinking: 'weighing the history' }} startedAt={null} />,
    );
    expect(html).toContain('weighing the history');
  });
});
