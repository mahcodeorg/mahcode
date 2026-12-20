import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { SettingsDialog } from './SettingsDialog';

const SERVER = {
  id: 'srv-1',
  name: 'Local',
  baseUrl: 'http://127.0.0.1:4040',
};

describe('SettingsDialog', () => {
  it('renders the two-pane Settings modal with General active by default', () => {
    const html = renderToStaticMarkup(
      <SettingsDialog
        server={SERVER}
        version="0.1.0"
        connection="open"
        onClose={vi.fn()}
        onManageServers={vi.fn()}
      />,
    );

    expect(html).toContain('Settings');
    expect(html).toContain('General');
    expect(html).toContain('Appearance');
    expect(html).toContain('Daemon');
    expect(html).toContain('Memory');
    expect(html).toContain('Quota');
    expect(html).toContain('Input Box');
    expect(html).toContain('Send message');
    expect(html).toContain('Enter');
    expect(html).toContain('Cmd+Enter');
  });
});
