import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { QuotaBlockInfo } from '../../api/types';
import { QuotaLimitCard } from './QuotaLimitCard';

const nowMs = Date.parse('2026-12-26T16:08:00Z');

const scheduled: QuotaBlockInfo = {
  provider: 'claude',
  provider_label: 'Claude',
  window_label: '5h',
  resets_at: '2026-12-26T17:20:00Z',
  resume_at: '2026-12-26T17:25:00Z',
  raw_message: 'Claude usage limit reached until 17:20Z',
  hit_at: '2026-12-26T16:00:00Z',
  auto_resume_scheduled: true,
  auto_resume_at: '2026-12-26T17:25:00Z',
};

describe('QuotaLimitCard', () => {
  it('renders warm amber header, countdown, auto-resume copy, and reassurance', () => {
    const html = renderToStaticMarkup(<QuotaLimitCard info={scheduled} nowMs={nowMs} />);
    expect(html).toContain('data-testid="quota-limit-card"');
    expect(html).toContain('border-l-warn');
    expect(html).toContain('Quota limit · Claude 5h');
    expect(html).toContain('in 1h 12m');
    expect(html).toContain('Wake-up scheduled for');
    expect(html).toContain('You can still send follow-up messages');
    expect(html).toContain('Show provider message');
    expect(html).not.toContain('data-testid="quota-limit-raw"');
  });

  it('renders unscheduled reset and unknown reset copy', () => {
    const unscheduledHtml = renderToStaticMarkup(
      <QuotaLimitCard info={{ ...scheduled, auto_resume_scheduled: false, auto_resume_at: null }} nowMs={nowMs} />,
    );
    expect(unscheduledHtml).toContain('Quota resets at');

    const unknownHtml = renderToStaticMarkup(
      <QuotaLimitCard
        info={{
          ...scheduled,
          resets_at: null,
          resume_at: null,
          auto_resume_scheduled: false,
          auto_resume_at: null,
        }}
        nowMs={nowMs}
      />,
    );
    expect(unknownHtml).toContain('Waiting for quota to reset.');
  });

  it('renders raw provider message when expanded', () => {
    const html = renderToStaticMarkup(<QuotaLimitCard info={scheduled} nowMs={nowMs} defaultExpanded />);
    expect(html).toContain('Hide provider message');
    expect(html).toContain('data-testid="quota-limit-raw"');
    expect(html).toContain('Claude usage limit reached until 17:20Z');
  });
});
