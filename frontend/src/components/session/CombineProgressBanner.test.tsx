import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { CombineProgressBanner } from './CombineProgressBanner';

describe('CombineProgressBanner', () => {
  it('renders active summarizing progress and Cancel & unlock button', () => {
    const html = renderToStaticMarkup(
      <CombineProgressBanner
        job={{
          job_id: 'job-1',
          stage: 'summarizing',
          completed: 4,
          total: 14,
          status: 'summarizing',
        }}
        onCancel={vi.fn()}
      />,
    );
    expect(html).toContain('Summarizing 4/14…');
    expect(html).toContain('Cancel &amp; unlock');
    expect(html).toContain('data-testid="combine-progress-banner"');
    expect(html).not.toContain('Resume');
  });

  it('renders paused/failed error with Resume and Cancel & unlock buttons', () => {
    const html = renderToStaticMarkup(
      <CombineProgressBanner
        job={{
          job_id: 'job-2',
          stage: 'paused',
          completed: 5,
          total: 10,
          status: 'paused',
          error: 'Model rate limited',
        }}
        onResume={vi.fn()}
        onCancel={vi.fn()}
      />,
    );
    expect(html).toContain('Combine paused');
    expect(html).toContain('5/10');
    expect(html).toContain('Model rate limited');
    expect(html).toContain('Resume');
    expect(html).toContain('Cancel &amp; unlock');
    expect(html).toContain('data-testid="combine-progress-banner-error"');
  });
});
