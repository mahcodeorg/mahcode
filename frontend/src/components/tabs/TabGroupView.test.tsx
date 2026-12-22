import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { LayoutTab, TabGroup } from '../../api/uiState';
import { isMobileSinglePane, TabGroupView } from './TabGroupView';

const tabs: Record<string, LayoutTab> = {
  t1: { id: 't1', kind: 'session', ref: 's1', title: 'Primary session', created_at: 1 },
  t2: { id: 't2', kind: 'file', ref: 'README.md', created_at: 2 },
};

const populatedGroup: TabGroup = {
  id: 'g1',
  tab_ids: ['t1', 't2'],
  active_tab_id: 't1',
  mru: ['t1', 't2'],
};

describe('TabGroupView (§5.3)', () => {
  it('renders TabStrip above the active tab content when compact is false', () => {
    const html = renderToStaticMarkup(
      <TabGroupView
        group={populatedGroup}
        tabs={tabs}
        active
        compact={false}
        onActivateTab={() => {}}
        onCloseTab={() => {}}
        renderTab={(tab) => <div data-testid="body">{`content:${tab.id}`}</div>}
      />,
    );
    expect(html).toContain('role="tablist"');
    expect(html).toContain('Primary session');
    expect(html).toContain('content:t1');
    expect(html).toContain('data-active="true"');
    expect(html).not.toContain('No open tab');
  });

  it('hides TabStrip when compact is true while rendering the active tab content', () => {
    const html = renderToStaticMarkup(
      <TabGroupView
        group={populatedGroup}
        tabs={tabs}
        active
        compact
        onActivateTab={() => {}}
        onCloseTab={() => {}}
        renderTab={(tab) => <div data-testid="body">{`content:${tab.id}`}</div>}
      />,
    );
    expect(html).not.toContain('role="tablist"');
    expect(html).not.toContain('data-testid="tab-strip-list"');
    expect(html).toContain('content:t1');
    expect(html).toContain('data-active="true"');
  });

  it('renders empty-group placeholder when active_tab_id is null', () => {
    const emptyGroup: TabGroup = {
      id: 'g2',
      tab_ids: [],
      active_tab_id: null,
      mru: [],
    };
    const html = renderToStaticMarkup(
      <TabGroupView
        group={emptyGroup}
        tabs={tabs}
        onActivateTab={() => {}}
        onCloseTab={() => {}}
        onNewTab={() => {}}
        renderTab={(tab) => <div>{tab.id}</div>}
      />,
    );
    expect(html).toContain('No open tab');
    expect(html).toContain('>New tab</button>');
    expect(html).toContain('data-active="false"');
  });

  it('renders empty-group placeholder when active_tab_id is missing from tabs', () => {
    const danglingGroup: TabGroup = {
      id: 'g3',
      tab_ids: ['missing'],
      active_tab_id: 'missing',
      mru: ['missing'],
    };
    const html = renderToStaticMarkup(
      <TabGroupView
        group={danglingGroup}
        tabs={tabs}
        onActivateTab={() => {}}
        onCloseTab={() => {}}
        renderTab={(tab) => <div>{tab.id}</div>}
      />,
    );
    expect(html).toContain('No open tab');
    expect(html).not.toContain('>New tab</button>');
  });

  it('detects mobile single-pane widths below 900px', () => {
    expect(isMobileSinglePane(0)).toBe(true);
    expect(isMobileSinglePane(390)).toBe(true);
    expect(isMobileSinglePane(899)).toBe(true);
    expect(isMobileSinglePane(900)).toBe(false);
    expect(isMobileSinglePane(1280)).toBe(false);
  });
});
