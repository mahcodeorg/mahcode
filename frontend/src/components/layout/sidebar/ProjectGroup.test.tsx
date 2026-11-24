import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { ProjectGroupModel } from '../../../session/sidebarModel';
import { ProjectGroup } from './ProjectGroup';
import type { RowHandlers } from './rowHandlers';

const noop = () => {};

const handlers: RowHandlers = {
  select: noop,
  isUnread: () => false,
  markRead: noop,
  markUnread: noop,
  togglePin: noop,
  toggleArchive: noop,
  rename: noop,
  remove: noop,
  copyId: noop,
  copyResume: noop,
};

function makeGroup(favorite: boolean): ProjectGroupModel {
  return {
    project: { id: 'p1', name: 'mahcode', path: '/code/mahcode', created_at: '2026-01-01T00:00:00Z' },
    favorite,
    visible: [],
    total: 0,
    hidden: 0,
    showingAll: false,
    lastActivity: 0,
  };
}

describe('ProjectGroup', () => {
  it('renders an unpressed favourite star toggle when not a favourite', () => {
    const html = renderToStaticMarkup(
      <ul>
        <ProjectGroup
          group={makeGroup(false)}
          collapsed={false}
          favorite={false}
          activeId={null}
          handlers={handlers}
          creating={false}
          onToggleCollapsed={noop}
          onToggleFavorite={noop}
          onToggleSeeAll={noop}
          onNewSession={noop}
          onCopyPath={noop}
          stats={{ sessions: 0, running: 0 }}
          onRemove={async () => true}
        />
      </ul>,
    );
    expect(html).toContain('aria-label="Add mahcode to favourites"');
    expect(html).toContain('aria-pressed="false"');
    expect(html).not.toContain('fill-current text-accent');
  });

  it('renders a filled, accent-coloured star and keeps it visible when favourite', () => {
    const html = renderToStaticMarkup(
      <ul>
        <ProjectGroup
          group={makeGroup(true)}
          collapsed={false}
          favorite={true}
          activeId={null}
          handlers={handlers}
          creating={false}
          onToggleCollapsed={noop}
          onToggleFavorite={noop}
          onToggleSeeAll={noop}
          onNewSession={noop}
          onCopyPath={noop}
          stats={{ sessions: 0, running: 0 }}
          onRemove={async () => true}
        />
      </ul>,
    );
    expect(html).toContain('aria-label="Remove mahcode from favourites"');
    expect(html).toContain('aria-pressed="true"');
    expect(html).toContain('fill-current text-accent');
    const clusterStart = html.indexOf('aria-label="Remove mahcode from favourites"');
    expect(clusterStart).toBeGreaterThan(-1);
  });
});
