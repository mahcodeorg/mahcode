import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { CompactionProgressCard } from './CompactionProgressCard';

describe('CompactionProgressCard', () => {
  it('shows the stage, the word count and the elapsed time, not the text', () => {
    const html = renderToStaticMarkup(
      <CompactionProgressCard
        progress={{ words: 212, writing: true, thinking: false }}
        startedAt={Date.now() - 5000}
      />,
    );
    expect(html).toContain('data-testid="compaction-progress-card"');
    expect(html).toContain('Writing the summary');
    expect(html).toContain('About 210 words written');
    expect(html).toContain('>5s<');
    expect(html).not.toContain('<pre');
  });

  it('has no Bot Context step', () => {
    const html = renderToStaticMarkup(<CompactionProgressCard progress={null} startedAt={null} />);
    expect(html).toContain('Compacting session…');
    expect(html).toContain('Reading the conversation');
    expect(html).toContain('The chat is locked until compaction finishes.');
    expect(html).not.toContain('Bot Context');
    expect(html).not.toContain('compaction-step-');
  });
});
