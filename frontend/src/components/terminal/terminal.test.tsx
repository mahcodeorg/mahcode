import { renderToStaticMarkup } from 'react-dom/server';
import { createRef } from 'react';
import { describe, expect, it } from 'vitest';
import type { TerminalRecord } from '../../api/terminals';
import { EXTRA_KEYS, NO_MODIFIERS } from '../../lib/termKeys';
import { ExtraKeys } from './ExtraKeys';
import { ScrollControls } from './ScrollControls';
import { TerminalTabs, type TerminalTabsProps } from './TerminalTabs';

const noop = () => {};

function tab(id: string, title: string): TerminalRecord {
  return { id, project_id: 'p', title, cwd: '/', cols: 80, rows: 24, status: 'running', save_history: false, created_at: '2026-01-01T00:00:00Z' } as TerminalRecord;
}

function tabs(mobile: boolean, over: Partial<TerminalTabsProps> = {}): string {
  return renderToStaticMarkup(
    <TerminalTabs
      terminals={[tab('a', 'zsh'), tab('b', 'server')]}
      activeTerminalId="b"
      mobile={mobile}
      editingId={null}
      draftTitle=""
      renameInputRef={createRef<HTMLInputElement>()}
      onDraftTitle={noop}
      onStartRename={noop}
      onCommitRename={noop}
      onCancelRename={noop}
      onSelectTab={noop}
      onCreateTab={noop}
      onCloseTab={noop}
      actions={<button type="button">act</button>}
      {...over}
    />,
  );
}

describe('ExtraKeys', () => {
  it('renders every key with a 44px tap target, scrollable horizontally', () => {
    const html = renderToStaticMarkup(<ExtraKeys modifiers={NO_MODIFIERS} onKey={noop} onToggleModifier={noop} />);
    for (const key of EXTRA_KEYS) expect(html).toContain(`data-key="${key.id}"`);
    expect(html.match(/min-h-\[44px\] min-w-\[44px\]/g)?.length).toBe(EXTRA_KEYS.length);
    expect(html).toContain('overflow-x-auto');
    expect(html).toContain('role="toolbar"');
  });

  it('shows armed sticky modifiers as pressed', () => {
    const html = renderToStaticMarkup(<ExtraKeys modifiers={{ ctrl: true, alt: false }} onKey={noop} onToggleModifier={noop} />);
    expect(html).toMatch(/aria-pressed="true"[^>]*data-key="ctrl"/);
    expect(html).toMatch(/aria-pressed="false"[^>]*data-key="alt"/);
  });

  it('pads for the home indicator only when asked', () => {
    const props = { modifiers: NO_MODIFIERS, onKey: noop, onToggleModifier: noop };
    expect(renderToStaticMarkup(<ExtraKeys {...props} safeBottom />)).toContain('pb-safe');
    expect(renderToStaticMarkup(<ExtraKeys {...props} />)).not.toContain('pb-safe');
  });
});

describe('TerminalTabs', () => {
  it('uses a tall, high-contrast strip on touch with the + pinned outside the scroller', () => {
    const html = tabs(true);
    expect(html).toContain('h-12');
    expect(html).toContain('h-9 max-w-[160px]');
    expect(html).toContain('border-accent/70 bg-white/[0.14] font-medium text-white');
    expect(html).toContain('aria-selected="true"');
    // The new-tab button follows the scroller's closing tag, not inside it.
    const scrollerEnd = html.indexOf('</div></div>', html.indexOf('role="tablist"'));
    expect(html.indexOf('aria-label="New terminal"')).toBeGreaterThan(scrollerEnd);
    expect(html).toContain('aria-label="Close zsh"');
  });

  it('keeps the compact desktop strip', () => {
    const html = tabs(false);
    expect(html).toContain('h-10 bg-black/50');
    expect(html).toContain('h-7 max-w-[180px]');
    expect(html).toContain('border-border bg-surface text-fg');
    expect(html).not.toContain('h-12');
  });
});

describe('ScrollControls', () => {
  it('renders nothing when there is no scrollback', () => {
    expect(renderToStaticMarkup(<ScrollControls atTop atBottom hasNewOutput={false} onTop={noop} onBottom={noop} />)).toBe('');
  });

  it('shows jump buttons and the new-output hint when scrolled up', () => {
    const html = renderToStaticMarkup(<ScrollControls atTop={false} atBottom={false} hasNewOutput onTop={noop} onBottom={noop} />);
    expect(html).toContain('Scroll to top');
    expect(html).toContain('Scroll to bottom');
    expect(html).toContain('New output');
  });

  it('hides "to bottom" at the bottom and "to top" at the top', () => {
    const atBottom = renderToStaticMarkup(<ScrollControls atTop={false} atBottom hasNewOutput={false} onTop={noop} onBottom={noop} />);
    expect(atBottom).toContain('Scroll to top');
    expect(atBottom).not.toContain('Scroll to bottom');
    const atTop = renderToStaticMarkup(<ScrollControls atTop atBottom={false} hasNewOutput={false} onTop={noop} onBottom={noop} />);
    expect(atTop).not.toContain('Scroll to top');
    expect(atTop).not.toContain('New output');
  });
});
