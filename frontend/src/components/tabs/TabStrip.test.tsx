import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { LayoutTab, TabGroup } from '../../api/uiState';
import { isLeavingContainer, renderTabKindIcon } from './PinnedTabButton';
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

  it('renders synced pinned tabs (including extensible view kinds) and a single preview slot', () => {
    const manyGroup: TabGroup = {
      id: 'g1',
      tab_ids: ['t1', 't2', 't3'],
      active_tab_id: 't3',
      mru: ['t3', 't2', 't1'],
    };
    const manyTabs: Record<string, LayoutTab> = {
      t1: { id: 't1', kind: 'session', ref: 's-pinned', title: 'Pinned Session', created_at: 1 },
      t2: { id: 't2', kind: 'session', ref: 's-legacy', title: 'Old Auto Tab', created_at: 2 },
      t3: { id: 't3', kind: 'session', ref: 's-active', title: 'Active Preview', created_at: 3 },
    };
    const html = renderToStaticMarkup(
      <TabStrip
        group={manyGroup}
        tabs={manyTabs}
        previewSlot
        pinnedTabs={[
          { id: 'pin:session:s-pinned', kind: 'session', ref: 's-pinned', title: 'Pinned Session', project_id: 'p1' },
          { id: 'pin:memories:memories', kind: 'memories', ref: 'memories', title: 'Memories' },
          { id: 'pin:automations:automations', kind: 'automations', ref: 'automations', title: 'Automations' },
        ]}
        activeSessionId="s-active"
        tabSubtitles={new Map([['s-pinned', 'mahcode'], ['s-active', 'web']])}
        tabTooltips={new Map([['s-active', 'Active Preview · web / main']])}
        onActivateTab={() => {}}
        onCloseTab={() => {}}
        onActivatePinnedTab={() => {}}
        onUnpinTab={() => {}}
        onPinSession={() => {}}
        onReorderPinnedTab={() => {}}
      />,
    );

    // Pinned tabs rendered with unpin controls and extensible kinds.
    expect(html).toContain('data-pinned="true"');
    expect(html).toContain('data-tab-kind="memories"');
    expect(html).toContain('data-tab-kind="automations"');
    expect(html).toContain('aria-label="Unpin Pinned Session"');
    expect(html).toContain('mahcode');

    // Legacy accumulated unpinned tab is hidden; pinned session is not duplicated.
    expect(html).not.toContain('Old Auto Tab');
    expect(html.match(/role="tab"/g)).toHaveLength(4); // 3 pinned tabs + 1 preview slot
    expect(html.match(/data-pinned-tab-id="pin:session:s-pinned"/g)).toHaveLength(1);

    // Active preview tab shows italic preview styling, project badge, tooltip, and Pin button.
    expect(html).toContain('data-preview="true"');
    expect(html).toContain('Active Preview');
    expect(html).toContain('aria-label="Pin Active Preview"');
    expect(html).toContain('Active Preview · web / main');
  });

  it('deduplicates pinned view tabs and highlights activeViewKind instead of session tabs', () => {
    const viewGroup: TabGroup = {
      id: 'g1',
      tab_ids: ['t1', 't2'],
      active_tab_id: 't2',
      mru: ['t2', 't1'],
    };
    const viewTabs: Record<string, LayoutTab> = {
      t1: { id: 't1', kind: 'session', ref: 's1', title: 'Pinned Session', created_at: 1 },
      t2: { id: 't2', kind: 'memories', ref: 'memories', title: 'Memories', created_at: 2 },
    };
    const html = renderToStaticMarkup(
      <TabStrip
        group={viewGroup}
        tabs={viewTabs}
        previewSlot
        pinnedTabs={[
          { id: 'pin:session:s1', kind: 'session', ref: 's1', title: 'Pinned Session' },
          { id: 'pin:memories:memories', kind: 'memories', ref: 'memories', title: 'Memories' },
        ]}
        activeSessionId="s1"
        activeViewKind="memories"
        onActivateTab={() => {}}
        onCloseTab={() => {}}
        onActivatePinnedTab={() => {}}
      />,
    );

    expect(html.match(/role="tab"/g)).toHaveLength(2);
    expect(html.match(/aria-selected="true"/g)).toHaveLength(1);
    expect(html).toMatch(/data-pinned-tab-id="pin:memories:memories"[^>]*aria-selected="true"|aria-selected="true"[^>]*data-pinned-tab-id="pin:memories:memories"/);
  });

  it('renders bot avatars for bot tabs and engine icons for normal session tabs', () => {
    const richGroup: TabGroup = {
      id: 'g1',
      tab_ids: ['t-bot', 't-claude', 't-ag', 't-codex', 't-term'],
      active_tab_id: 't-bot',
      mru: ['t-bot', 't-claude', 't-ag', 't-codex', 't-term'],
    };
    const richTabs: Record<string, LayoutTab> = {
      't-bot': { id: 't-bot', kind: 'session', ref: 's-bot', title: 'Helper Bot', created_at: 1 },
      't-claude': { id: 't-claude', kind: 'session', ref: 's-claude', title: 'Claude Task', created_at: 2 },
      't-ag': { id: 't-ag', kind: 'session', ref: 's-ag', title: 'AG Task', created_at: 3 },
      't-codex': { id: 't-codex', kind: 'session', ref: 's-codex', title: 'Codex Task', created_at: 4 },
      't-term': { id: 't-term', kind: 'terminal', ref: 'term-1', title: 'Shell', created_at: 5 },
    };
    const html = renderToStaticMarkup(
      <TabStrip
        group={richGroup}
        tabs={richTabs}
        pinnedTabs={[
          { id: 'pin:session:s-bot', kind: 'session', ref: 's-bot', title: 'Helper Bot' },
        ]}
        tabBotIcons={new Map([['s-bot', 'avatar:5']])}
        tabEngines={
          new Map([
            ['s-claude', 'claude-code'],
            ['s-ag', 'antigravity'],
            ['s-codex', 'codex'],
          ])
        }
        onActivateTab={() => {}}
        onCloseTab={() => {}}
        onActivatePinnedTab={() => {}}
      />,
    );

    expect(html).toContain('h-4 w-4');
    expect(html).toContain('rounded-[4px]');
    expect(html).toContain('aria-label="Claude Code"');
    expect(html).toContain('aria-label="Antigravity"');
    expect(html).toContain('aria-label="Codex"');
    expect(html).toContain('background-size:1000% 1000%');
    // Compact tab bot avatar never renders the oversized compacting badge.
    expect(html).not.toContain('data-bot-compacting="true"');

    // Helper direct checks for native fallback & panel icons.
    const nativeHtml = renderToStaticMarkup(renderTabKindIcon('session', 'working'));
    expect(nativeHtml).not.toContain('Claude Code');
    expect(nativeHtml).not.toContain('background-size:1000% 1000%');
  });

  it('detects drag leave boundaries safely without false negatives', () => {
    const inside = {} as Node;
    const outside = {} as Node;
    const container = { contains: (n: Node | null) => n === inside };
    expect(isLeavingContainer(container, null)).toBe(true);
    expect(isLeavingContainer(container, outside as unknown as EventTarget)).toBe(true);
  });
});
