import type { ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { SettingsDialog } from './SettingsDialog';

vi.mock('../ui/Sheet', () => ({
  Sheet: ({ title, children, footer }: { title: string; children: ReactNode; footer?: ReactNode }) => (
    <div>
      <h2>{title}</h2>
      {children}
      {footer}
    </div>
  ),
}));

const SERVER = {
  id: 'srv-1',
  name: 'Local',
  baseUrl: 'http://127.0.0.1:4040',
};

describe('SettingsDialog', () => {
  it('renders Appearance, Composer, and Connected daemon sections', () => {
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
    expect(html).toContain('Appearance');
    expect(html).toContain('System');
    expect(html).toContain('Light');
    expect(html).toContain('Dark');
    expect(html).toContain('Compact');
    expect(html).toContain('Default');
    expect(html).toContain('Large');
    expect(html).toContain('Send on Enter');
    expect(html).toContain('Connected daemon');
    expect(html).toContain('http://127.0.0.1:4040 · v0.1.0');
    expect(html).toContain('Manage servers');
  });
});
