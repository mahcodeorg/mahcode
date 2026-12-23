import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { DEFAULT_UI_PREFS } from '../../api/uiState';
import { SidebarOptionsMenu } from './SidebarOptionsMenu';

describe('SidebarOptionsMenu (§5.2)', () => {
  it('renders nothing when closed', () => {
    const html = renderToStaticMarkup(
      <SidebarOptionsMenu open={false} prefs={DEFAULT_UI_PREFS.sidebar} onChange={() => {}} />,
    );
    expect(html).toBe('');
  });

  it('renders accessible menu with group, sort, filter, and toggle options', () => {
    const html = renderToStaticMarkup(
      <SidebarOptionsMenu
        open
        prefs={{
          ...DEFAULT_UI_PREFS.sidebar,
          group_by: 'status',
          sort: 'recent',
          filter: 'unread',
          show_archived: true,
          show_external_worktrees: false,
          show_empty_primary: true,
          show_models: false,
        }}
        onChange={() => {}}
        onClose={() => {}}
      />,
    );

    expect(html).toContain('role="menu"');
    expect(html).toContain('aria-label="Sidebar options"');
    expect(html).toContain('aria-label="Close options"');

    // Group by options
    expect(html).toContain('Project');
    expect(html).toContain('Status');
    expect(html).toContain('None');

    // Sort options
    expect(html).toContain('Recent (rows move)');
    expect(html).toContain('Recent');
    expect(html).toContain('Name');
    expect(html).toContain('Manual');

    // Filter options
    expect(html).toContain('All');
    expect(html).toContain('Active');
    expect(html).toContain('Unread');

    // Toggle options
    expect(html).toContain('Show archived');
    expect(html).toContain('Show external worktrees');
    expect(html).toContain('Show empty primary');
    expect(html).toContain('Show models');

    // Radio and checkbox roles with checked counts:
    // 3 selected radios (status, recent, unread) + 2 checked toggles (show_archived, show_empty_primary) = 5
    const checkedMatches = html.match(/aria-checked="true"/g) ?? [];
    expect(checkedMatches).toHaveLength(5);
    const uncheckedMatches = html.match(/aria-checked="false"/g) ?? [];
    expect(uncheckedMatches).toHaveLength(8);
  });

  it('omits close button when onClose is not provided', () => {
    const html = renderToStaticMarkup(
      <SidebarOptionsMenu open prefs={DEFAULT_UI_PREFS.sidebar} onChange={() => {}} />,
    );
    expect(html).not.toContain('aria-label="Close options"');
  });
});
