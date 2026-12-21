import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { Bot } from 'lucide-react';
import { callComponent } from '../../../testutil/callComponent';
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
  it('renders worker-side task and message rows with markdown body and preview', () => {
    const taskHtml = renderToStaticMarkup(
      <OriginMessageRow
        kind="task"
        originTitle="coordinator"
        originSessionId="coord-1"
        body={'Fix **ACME-412**\nSecond line'}
        time="3:02 PM"
        onOpen={() => {}}
      />,
    );
    expect(taskHtml).toContain('Task from');
    expect(taskHtml).toContain('coordinator');
    expect(taskHtml).toContain('Fix **ACME-412** Second line');
    expect(taskHtml).toContain('aria-label="Open coordinator"');
    expect(taskHtml).toContain('3:02 PM');
    expect(taskHtml).toContain('aria-expanded="false"');
    expect(taskHtml).not.toContain('<strong>ACME-412</strong>');

    const msgHtml = renderToStaticMarkup(
      <OriginMessageRow
        kind="message"
        originTitle="tax-rules"
        originSessionId="w-1"
        body="Updated **tax** table"
        defaultOpen
      />,
    );
    expect(msgHtml).toContain('Message from');
    expect(msgHtml).toContain('tax-rules');
    expect(msgHtml).toContain('aria-expanded="true"');
    expect(msgHtml).toContain('<strong>tax</strong>');
  });

  it('falls back to "another session" when originTitle is missing and wires onOpen', () => {
    const onOpen = vi.fn();
    const html = renderToStaticMarkup(
      <OriginMessageRow
        kind="task"
        originTitle={null}
        originSessionId="coord-1"
        body="Do the thing"
        onOpen={onOpen}
      />,
    );
    expect(html).toContain('another session');
    expect(html).toContain('aria-label="Open another session"');

    const element = callComponent(OriginMessageRow, {
      kind: 'task',
      originTitle: null,
      originSessionId: 'coord-1',
      body: 'Do the thing',
      onOpen,
    });
    expect(typeof element.props.onOpen).toBe('function');
    element.props.onOpen();
    expect(onOpen).toHaveBeenCalledTimes(1);
  });
});
