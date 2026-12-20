import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { Bot } from 'lucide-react';
import { OriginMessageRow, TimelineRow } from './TimelineRow';

describe('TimelineRow', () => {
  it('renders a 28px row with 16px icon slot, title, meta, and 20px right slot', () => {
    const html = renderToStaticMarkup(
      <TimelineRow
        icon={<Bot className="h-3.5 w-3.5" />}
        prefix="Started worker"
        title="tax-rules"
        meta="3:02 PM"
        onOpen={() => {}}
      >
        <div>Latest worker output</div>
      </TimelineRow>,
    );
    expect(html).toContain('min-h-[28px]');
    expect(html).toContain('h-4 w-4');
    expect(html).toContain('h-5 w-5');
    expect(html).toContain('Started worker');
    expect(html).toContain('tax-rules');
    expect(html).toContain('3:02 PM');
    expect(html).toContain('aria-expanded="false"');
    expect(html).not.toContain('Latest worker output');
  });

  it('renders expanded body when defaultOpen is true', () => {
    const html = renderToStaticMarkup(
      <TimelineRow icon={<Bot className="h-3.5 w-3.5" />} title="tax-rules" defaultOpen>
        <div>Full worker message</div>
      </TimelineRow>,
    );
    expect(html).toContain('aria-expanded="true"');
    expect(html).toContain('Full worker message');
  });
});

describe('OriginMessageRow', () => {
  it('renders worker-side task and message rows', () => {
    const taskHtml = renderToStaticMarkup(
      <OriginMessageRow
        kind="task"
        originTitle="coordinator"
        originSessionId="coord-1"
        summary="Fix ACME-412"
        body="Full task instructions"
        time="3:02 PM"
        onOpen={() => {}}
      />,
    );
    expect(taskHtml).toContain('Task from coordinator');
    expect(taskHtml).toContain('Fix ACME-412');
    expect(taskHtml).toContain('3:02 PM');
    expect(taskHtml).toContain('aria-expanded="false"');

    const msgHtml = renderToStaticMarkup(
      <OriginMessageRow
        kind="message"
        originTitle="tax-rules"
        originSessionId="w-1"
        body="Updated tax table"
        defaultOpen
      />,
    );
    expect(msgHtml).toContain('Message from tax-rules');
    expect(msgHtml).toContain('Updated tax table');
  });
});
