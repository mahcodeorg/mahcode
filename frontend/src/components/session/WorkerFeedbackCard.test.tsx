import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { parseWorkerFeedback } from '../../lib/workerFeedback';
import { WorkerFeedbackCard } from './WorkerFeedbackCard';

const COMPLETED_MSG = [
  '[worker "Refactor parser" (0f8fad5b-d9cb-469f-a165-70867728950e, workspace: main) finished: completed]',
  'Completed refactor across 3 files.',
  '',
  'All checks passed.',
].join('\n');

describe('WorkerFeedbackCard', () => {
  it('renders collapsed by default with ~100px max height, fade gradient, metadata, and toggle', () => {
    const feedback = parseWorkerFeedback(COMPLETED_MSG)!;
    const html = renderToStaticMarkup(
      <WorkerFeedbackCard feedback={feedback} time="3:42 PM" onOpenSession={vi.fn()} />,
    );

    expect(html).toContain('data-testid="worker-feedback-card"');
    expect(html).toContain('border-l-notice-worker/70');
    expect(html).toContain('text-notice-worker');
    expect(html).not.toContain('border-l-attention');
    expect(html).toContain('Worker');
    expect(html).toContain('Refactor parser');
    expect(html).toContain('0f8fad5b');
    expect(html).toContain('aria-label="Open worker session Refactor parser"');
    expect(html).toContain('main');
    expect(html).toContain('completed');
    expect(html).toContain('text-success');
    expect(html).toContain('3:42 PM');
    expect(html).toContain('max-h-[100px] overflow-hidden');
    expect(html).toContain('bg-gradient-to-t from-panel');
    expect(html).toContain('aria-expanded="false"');
    expect(html).toContain('Show full report');
  });

  it('renders expanded state without max-height clamp or bottom fade', () => {
    const feedback = parseWorkerFeedback(COMPLETED_MSG)!;
    const html = renderToStaticMarkup(
      <WorkerFeedbackCard feedback={feedback} defaultExpanded />,
    );

    expect(html).not.toContain('max-h-[100px]');
    expect(html).not.toContain('bg-gradient-to-t from-panel');
    expect(html).toContain('aria-expanded="true"');
    expect(html).toContain('Collapse');
    expect(html).toContain('Completed refactor across 3 files.');
  });

  it('renders faulted status pill in danger colors and static badge when onOpenSession is omitted', () => {
    const feedback = parseWorkerFeedback(
      '[worker "Deploy staging" (deadbeef-1234) finished: faulted]\nExit code 2',
    )!;
    const html = renderToStaticMarkup(<WorkerFeedbackCard feedback={feedback} />);

    expect(html).toContain('faulted');
    expect(html).toContain('text-danger');
    expect(html).toContain('deadbeef');
    expect(html).not.toContain('aria-label="Open worker session');
  });

  it('renders needs-input worker notice with attention badge', () => {
    const feedback = parseWorkerFeedback(
      '[worker "Deploy" (abc12345) needs input (question): Which environment?]',
    )!;
    const html = renderToStaticMarkup(<WorkerFeedbackCard feedback={feedback} />);

    expect(html).toContain('data-testid="worker-feedback-card"');
    expect(html).toContain('needs input (question)');
    expect(html).toContain('Which environment?');
  });
});
