import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { ServerTab } from './serverTabModel';
import { ServerTabs } from './ServerTabs';

const tab = (over: Partial<ServerTab>): ServerTab => ({
  id: 'a',
  name: 'Main',
  relay: false,
  active: false,
  status: 'idle',
  shortcut: 1,
  title: 'Main — ⌘1 · status unknown',
  ...over,
});

const noop = () => {};

describe('ServerTabs', () => {
  it('renders one tab per server with status, tooltip, relay glyph and the current tab selected', () => {
    const html = renderToStaticMarkup(
      <ServerTabs
        mac
        tabs={[
          tab({ id: 'a', active: true, status: 'connected', title: 'Main — ⌘1 · connected' }),
          tab({ id: 'b', name: 'Oracle', status: 'error', shortcut: 2, title: 'Oracle — ⌘2 · unreachable' }),
          tab({ id: 'c', name: 'Studio (via relay)', relay: true, shortcut: 3, title: 'Studio — ⌘3' }),
        ]}
        onSelect={noop}
        onAddServer={noop}
        onPair={noop}
        onManage={noop}
      />,
    );
    expect(html).toContain('role="tablist"');
    expect(html.match(/role="tab"/g)).toHaveLength(3);
    expect(html.match(/aria-selected="true"/g)).toHaveLength(1);
    expect(html).toContain('title="Main — ⌘1 · connected"');
    expect(html).toContain('bg-success');
    expect(html).toContain('bg-danger');
    expect(html).toContain('aria-label="via relay"');
    expect(html).toContain('aria-label="All servers"');
  });
});
