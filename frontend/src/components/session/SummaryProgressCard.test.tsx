import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { EMPTY_PROGRESS, type SummaryProgress } from '../../session/summaryProgress';
import { SUMMARY_STEPS, SummaryProgressCard, wordsText } from './SummaryProgressCard';

const render = (progress: Partial<SummaryProgress> | null, finishing = false): string =>
  renderToStaticMarkup(
    <SummaryProgressCard
      headline="Handing off"
      progress={progress && { ...EMPTY_PROGRESS, ...progress }}
      finishing={finishing}
      steps={[...SUMMARY_STEPS, { stage: 'finishing', label: 'Create' }]}
    />,
  );

const states = (html: string): string[] => [...html.matchAll(/data-state="(\w+)"/g)].map((m) => m[1]!);

describe('SummaryProgressCard stages', () => {
  it.each([
    ['before any output', null, false, 'Reading the conversation', ['active', 'pending', 'pending']],
    ['while queued', { queued: true }, false, 'Not started yet', ['pending', 'pending', 'pending']],
    ['while reasoning', { thinking: true }, false, 'Thinking it through', ['active', 'pending', 'pending']],
    ['while writing', { writing: true }, false, 'Writing the summary', ['done', 'active', 'pending']],
    ['when applying', { writing: true }, true, 'Finishing up', ['done', 'done', 'active']],
  ])('shows the stage %s', (_name, progress, finishing, label, expected) => {
    const html = render(progress, finishing);
    expect(html).toContain(label);
    expect(states(html)).toEqual(expected);
  });

  it('keeps the wait and retry messages, with the error as a tooltip', () => {
    expect(render({ queued: true })).toContain('Waiting for a free slot');
    const retry = render({ retry: { attempt: 2, max_retries: 5, retry_in_seconds: 8, error: 'overloaded' } });
    expect(retry).toContain('Retrying 2 of 5 in 8s');
    expect(retry).toContain('title="overloaded"');
  });

  it('announces the stage but neither the clock nor the word count', () => {
    const html = renderToStaticMarkup(
      <SummaryProgressCard
        headline="Handing off"
        startedAt={Date.now() - 5000}
        progress={{ ...EMPTY_PROGRESS, writing: true, words: 500 }}
      />,
    );
    const live = /role="status"[^>]*>([^<]*)</.exec(html)?.[1];
    expect(live).toBe('Handing off Writing the summary');
    expect(html.match(/aria-live/g)).toHaveLength(1);
  });

  it('counts words only once there are some, and never claims a percentage', () => {
    expect(wordsText(3)).toBeNull();
    expect(wordsText(44)).toBe('About 40 words written');
    expect(render({ writing: true, words: 900 })).not.toContain('%');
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
    expect(html).toContain('The chat is locked until this finishes.');
  });
});
