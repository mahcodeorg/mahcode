import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { AppShell } from './AppShell';
import { HeaderBar } from './HeaderBar';
import { StatusBar } from './StatusBar';

describe('AppShell, HeaderBar & StatusBar (§5.1, §5.6)', () => {
  it('renders all slots when panels are open', () => {
    const html = renderToStaticMarkup(
      <AppShell
        header={<HeaderBar title="mahcode" subtitle="main" onOpenPalette={() => {}} />}
        sidebar={<div>sidebar-slot</div>}
        main={<div>main-slot</div>}
        rightPanel={<div>right-slot</div>}
        statusBar={<StatusBar items={[{ id: 'q', label: 'Claude', value: '82%', tone: 'ok' }]} />}
        sidebarOpen
        rightPanelOpen
      />,
    );
    expect(html).toContain('mahcode');
    expect(html).toContain('sidebar-slot');
    expect(html).toContain('main-slot');
    expect(html).toContain('right-slot');
    expect(html).toContain('82%');
    expect(html).toContain('Ctrl+K');
  });

  it('hides sidebar and rightPanel when closed', () => {
    const html = renderToStaticMarkup(
      <AppShell
        sidebar={<div>sidebar-slot</div>}
        main={<div>main-slot</div>}
        rightPanel={<div>right-slot</div>}
        sidebarOpen={false}
        rightPanelOpen={false}
      />,
    );
    expect(html).toContain('main-slot');
    expect(html).not.toContain('sidebar-slot');
    expect(html).not.toContain('right-slot');
  });
});
