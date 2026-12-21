import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { LayoutTab, TabGroup } from '../../api/uiState';
import { SplitView } from './SplitView';
import { TabStrip } from './TabStrip';

const group: TabGroup = {
  id: 'g1',
  tab_ids: ['t1', 't2'],
  active_tab_id: 't1',
  mru: ['t1', 't2'],
};

const tabs: Record<string, LayoutTab> = {
  t1: { id: 't1', kind: 'session', ref: 's1', title: 'Main chat', created_at: 1 },
  t2: { id: 't2', kind: 'diff', ref: 'src/app.ts', created_at: 2 },
};

describe('TabStrip & SplitView (§5.3)', () => {
  it('renders tabs with active selection and close buttons', () => {
    const html = renderToStaticMarkup(
      <TabStrip
        group={group}
        tabs={tabs}
        onActivateTab={() => {}}
        onCloseTab={() => {}}
        onNewTab={() => {}}
      />,
    );
    expect(html).toContain('role="tablist"');
    expect(html).toContain('aria-selected="true"');
    expect(html).toContain('Main chat');
    expect(html).toContain('src/app.ts');
    expect(html).toContain('aria-label="New tab"');
  });

  it('keeps window controls outside the scrolling tab list', () => {
    const html = renderToStaticMarkup(
      <TabStrip
        group={group}
        tabs={tabs}
        onActivateTab={() => {}}
        onCloseTab={() => {}}
        leading={<button type="button">LEAD</button>}
        trailing={<button type="button">TRAIL</button>}
      />,
    );
    const list = html.indexOf('role="tablist"');
    expect(html.indexOf('LEAD')).toBeLessThan(list);
    expect(html.indexOf('TRAIL')).toBeGreaterThan(html.indexOf('Main chat'));
  });

  it('shows the unsent draft as the active tab and deselects the others', () => {
    const html = renderToStaticMarkup(
      <TabStrip group={group} tabs={tabs} onActivateTab={() => {}} onCloseTab={() => {}} draftTab={{ label: 'New session', onClose: () => {} }} />,
    );
    expect(html).toContain('New session');
    expect(html).toContain('aria-label="Discard new session"');
    expect(html.match(/aria-selected="true"/g)).toHaveLength(1);
  });

  it('keeps the smaller strip on phones', () => {
    const phone = renderToStaticMarkup(<TabStrip group={group} tabs={tabs} onActivateTab={() => {}} onCloseTab={() => {}} compact />);
    const desk = renderToStaticMarkup(<TabStrip group={group} tabs={tabs} onActivateTab={() => {}} onCloseTab={() => {}} />);
    expect(phone).toContain('h-9');
    expect(desk).toContain('h-11');
  });

  it('renders binary split tree with separator handle', () => {
    const html = renderToStaticMarkup(
      <SplitView
        node={{
          type: 'split',
          dir: 'row',
          ratio: 0.6,
          a: { type: 'leaf', group_id: 'g1' },
          b: { type: 'leaf', group_id: 'g2' },
        }}
        renderGroup={(gid) => <div>{`pane:${gid}`}</div>}
      />,
    );
    expect(html).toContain('pane:g1');
    expect(html).toContain('pane:g2');
    expect(html).toContain('role="separator"');
    expect(html).toContain('60.00%');
  });
});
