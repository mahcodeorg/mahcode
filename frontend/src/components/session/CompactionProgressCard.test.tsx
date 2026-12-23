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

describe('CompactionProgressCard with Bot Context', () => {
  const preview = { text: 'checkpoint so far', thinking: '' };
  const context = { status: 'running' as const, stage: 'extracting' as const, chunk: 2, chunks: 5 };
  const card = (props: Partial<Parameters<typeof CompactionProgressCard>[0]>) =>
    renderToStaticMarkup(<CompactionProgressCard preview={preview} startedAt={null} contextEnabled {...props} />);

  it('is unchanged with the feature off', () => {
    const plain = renderToStaticMarkup(<CompactionProgressCard preview={preview} startedAt={null} />);
    const withSteps = renderToStaticMarkup(
      <CompactionProgressCard
        preview={preview}
        startedAt={null}
        steps={{ summary: 'running', context: null }}
      />,
    );
    expect(withSteps).toBe(plain);
    expect(plain).not.toContain('Updating Bot Context');
  });

  it('shows both steps, with the stage and part of the context job', () => {
    const html = card({ steps: { summary: 'running', context } });
    expect(html).toContain('Writing summary');
    expect(html).toContain('checkpoint so far');
    expect(html).toContain('Updating Bot Context');
    expect(html).toContain('Extracting facts · part 2 of 5');
    expect(html).toContain('The chat is locked');
  });

  it('omits the part when there is one chunk', () => {
    expect(card({ steps: { summary: 'running', context: { ...context, chunks: 1 } } })).not.toContain(
      'part 2',
    );
  });

  it('shows the summary card without Waiting to start during normal compaction', () => {
    const html = card({ steps: null });
    expect(html).toContain('Compacting session…');
    expect(html).toContain('checkpoint so far');
    expect(html).toContain('The chat is locked until compaction finishes.');
    expect(html).not.toContain('Updating Bot Context');
    expect(html).not.toContain('Waiting to start…');
  });

  it('shows the summary done while the compaction waits for the context step', () => {
    const html = card({ steps: { summary: 'done', context } });
    expect(html).toContain('data-testid="compaction-step-summary" data-status="done"');
    expect(html).toContain('data-testid="compaction-step-context" data-status="running"');
    expect(html).toContain('Compacting session…');
    expect(html).toContain('The chat is locked');
    expect(html).not.toContain('checkpoint so far');
    expect(html).not.toContain('Dismiss');
  });

  it('says a failed context step left the previous page', () => {
    const html = card({
      compacting: false,
      onDismiss: () => undefined,
      steps: { summary: 'done', context: { ...context, status: 'failed' } },
    });
    expect(html).toContain('The compaction still completed with the previous page.');
    expect(html).toContain('Dismiss');
    expect(html).toContain('You can keep chatting.');
  });

  it('renders skipped summary with running Bot Context update unlocked', () => {
    const html = card({
      compacting: false,
      onDismiss: () => undefined,
      steps: { summary: 'skipped', context },
    });
    expect(html).toContain('data-testid="compaction-step-summary" data-status="skipped"');
    expect(html).toContain('Skipped');
    expect(html).toContain('No older turns to summarize yet (recent turns are kept verbatim).');
    expect(html).toContain('Updating Bot Context…');
    expect(html).toContain('Updating in the background — you can keep chatting.');
    expect(html).not.toContain('snake-border');
    expect(html).not.toContain('Dismiss');
  });

  it('renders skipped summary with finished Bot Context update and Dismiss button', () => {
    const doneHtml = card({
      compacting: false,
      onDismiss: () => undefined,
      steps: { summary: 'skipped', context: { ...context, status: 'done' } },
    });
    expect(doneHtml).toContain('Bot Context updated');
    expect(doneHtml).toContain('Dismiss');
    expect(doneHtml).toContain('You can keep chatting.');

    const failedHtml = card({
      compacting: false,
      onDismiss: () => undefined,
      steps: { summary: 'skipped', context: { ...context, status: 'failed' } },
    });
    expect(failedHtml).toContain('Bot Context update failed');
    expect(failedHtml).toContain('Update failed. Your existing Bot Context page is unchanged.');
    expect(failedHtml).toContain('Dismiss');
  });
});
