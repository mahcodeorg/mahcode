import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { OriginMessageCard } from './OriginMessageCard';

const BODY = [
  'Новое в mailbox от коворкеров (автопроверка):',
  '',
  '### #169 · 2026-12-28 16:02 EET · nchanged-agent -> varg-agent',
  'Type: heads-up',
].join('\n');

describe('OriginMessageCard', () => {
  it('renders collapsed by default with session accent, pill, title, open button, and expander', () => {
    const html = renderToStaticMarkup(
      <OriginMessageCard
        kind="message"
        originTitle="Mailbox check (every 5 min)"
        originSessionId="sess-123"
        body={BODY}
        time="4:05 PM"
        onOpen={vi.fn()}
      />,
    );

    expect(html).toContain('data-testid="origin-message-card"');
    expect(html).toContain('border-l-accent');
    expect(html).toContain('text-accent');
    expect(html).toContain('From session');
    expect(html).toContain('Mailbox check (every 5 min)');
    expect(html).toContain('aria-label="Open Mailbox check (every 5 min)"');
    expect(html).toContain('4:05 PM');
    expect(html).toContain('max-h-[100px] overflow-hidden');
    expect(html).toContain('bg-gradient-to-t from-panel');
    expect(html).toContain('aria-expanded="false"');
    expect(html).toContain('Show full message');
  });

  it('renders Task from pill for initial task and expanded state when defaultExpanded is true', () => {
    const html = renderToStaticMarkup(
      <OriginMessageCard
        kind="task"
        originTitle="Coordinator"
        originSessionId="coord-1"
        body="Run the **suite**"
        defaultExpanded
      />,
    );

    expect(html).toContain('Task from');
    expect(html).toContain('Coordinator');
    expect(html).not.toContain('max-h-[100px]');
    expect(html).toContain('aria-expanded="true"');
    expect(html).toContain('Collapse');
    expect(html).toContain('<strong>suite</strong>');
  });

  it('falls back to "another session" when originTitle is missing', () => {
    const html = renderToStaticMarkup(
      <OriginMessageCard kind="message" originTitle={null} originSessionId="s-1" body="Ping" />,
    );

    expect(html).toContain('another session');
  });
});
