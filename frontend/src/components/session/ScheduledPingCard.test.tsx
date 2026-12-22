import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { parseScheduledPing } from '../../lib/scheduledPing';
import { ScheduledPingCard } from './ScheduledPingCard';

const PING_MSG = [
  '[Scheduled ping — "OKX futures block check (every 3h)"]',
  'Scheduled check: has OKX lifted the 51024 restriction on X-Perps?',
  '',
  'Run okx_leverage_probe.sh once and report any change.',
].join('\n');

describe('ScheduledPingCard', () => {
  it('renders collapsed by default with scheduler styling, badge, icon, title, and toggle', () => {
    const ping = parseScheduledPing(PING_MSG)!;
    const html = renderToStaticMarkup(<ScheduledPingCard ping={ping} time="4:15 PM" />);

    expect(html).toContain('data-testid="scheduled-ping-card"');
    expect(html).toContain('border-l-unread');
    expect(html).toContain('text-unread');
    expect(html).toContain('Scheduled ping');
    expect(html).toContain('OKX futures block check (every 3h)');
    expect(html).toContain('4:15 PM');
    expect(html).toContain('lucide-calendar-clock');
    expect(html).toContain('max-h-[100px] overflow-hidden');
    expect(html).toContain('bg-gradient-to-t from-panel');
    expect(html).toContain('aria-expanded="false"');
    expect(html).toContain('Show full prompt');
  });

  it('renders expanded state without max-height clamp or bottom fade', () => {
    const ping = parseScheduledPing(PING_MSG)!;
    const html = renderToStaticMarkup(<ScheduledPingCard ping={ping} defaultExpanded />);

    expect(html).not.toContain('max-h-[100px]');
    expect(html).not.toContain('bg-gradient-to-t from-panel');
    expect(html).toContain('aria-expanded="true"');
    expect(html).toContain('Collapse');
    expect(html).toContain('Run okx_leverage_probe.sh once and report any change.');
  });

  it('omits body and expand toggle when ping body is empty', () => {
    const ping = parseScheduledPing('[Scheduled ping — "Header only"]')!;
    const html = renderToStaticMarkup(<ScheduledPingCard ping={ping} />);

    expect(html).toContain('data-testid="scheduled-ping-card"');
    expect(html).toContain('Header only');
    expect(html).not.toContain('data-testid="scheduled-ping-body"');
    expect(html).not.toContain('Show full prompt');
  });
});
