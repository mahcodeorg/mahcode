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
  it('renders a full-width host selector for the active local server without tight tab truncation', () => {
    const html = renderToStaticMarkup(
      <ServerTabs
        mac
        tabs={[
          tab({
            id: 'a',
            name: 'Home MacBook Pro',
            active: true,
            status: 'connected',
            title: 'Home MacBook Pro — ⌘1 · connected',
          }),
          tab({ id: 'b', name: 'Studio', relay: true, status: 'idle', shortcut: 2, title: 'Studio — ⌘2 · status unknown · via relay' }),
        ]}
        onSelect={noop}
        onAddServer={noop}
        onPair={noop}
        onManage={noop}
      />,
    );
    expect(html).toContain('w-full');
    expect(html).not.toContain('max-w-[132px]');
    expect(html).toContain('Home MacBook Pro');
    expect(html).toContain('>Local<');
    expect(html).toContain('bg-success');
    expect(html).toContain('title="Home MacBook Pro — ⌘1 · connected"');
    expect(html).toContain('aria-haspopup="menu"');
    expect(html).toContain('aria-label="All servers · Home MacBook Pro"');
  });

  it('renders a Relay badge when the active server is relayed', () => {
    const html = renderToStaticMarkup(
      <ServerTabs
        mac
        tabs={[
          tab({
            id: 'c',
            name: 'Studio',
            relay: true,
            active: true,
            status: 'connecting',
            shortcut: 1,
            title: 'Studio — ⌘1 · connecting · via relay',
          }),
        ]}
        onSelect={noop}
        onAddServer={noop}
        onPair={noop}
        onManage={noop}
      />,
    );
    expect(html).toContain('Studio');
    expect(html).toContain('Relay');
    expect(html).toContain('aria-label="via relay"');
    expect(html).toContain('bg-warn pulse-dot');
    expect(html).not.toContain('>Local<');
  });
});
