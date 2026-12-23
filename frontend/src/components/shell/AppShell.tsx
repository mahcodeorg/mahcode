import type { ReactNode } from 'react';
import { SIDEBAR_DEFAULT } from '../layout/SidebarResizer';

export interface AppShellProps {
  header?: ReactNode;
  rail?: ReactNode;
  sidebar?: ReactNode;
  main: ReactNode;
  rightPanel?: ReactNode;
  statusBar?: ReactNode;
  sidebarOpen?: boolean;
  sidebarWidth?: number;
  rightPanelOpen?: boolean;
  rightPanelWidth?: number;
}

/**
 * Composable desktop workspace shell (§5.1). Exposes `header`, `rail`, `sidebar`,
 * `main`, `rightPanel`, and `statusBar` slots so E5 (tabs/splits), E7 (review
 * panel), and E8 (palette/multi-host) plug in independently.
 */
export function AppShell({
  header,
  rail,
  sidebar,
  main,
  rightPanel,
  statusBar,
  sidebarOpen = true,
  sidebarWidth = SIDEBAR_DEFAULT,
  rightPanelOpen = false,
  rightPanelWidth = 420,
}: AppShellProps) {
  return (
    <div className="app-shell flex w-full flex-col overflow-hidden bg-bg text-fg">
      {header}
      <div className="flex min-h-0 flex-1 overflow-hidden">
        {rail}

        {sidebar && sidebarOpen ? (
          <aside
            aria-label="Sidebar"
            style={{ width: sidebarWidth }}
            className="flex min-h-0 shrink-0 flex-col overflow-hidden border-r border-border bg-shell"
          >
            {sidebar}
          </aside>
        ) : null}

        <main className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-surface">
          {main}
        </main>

        {rightPanel && rightPanelOpen ? (
          <aside
            aria-label="Review panel"
            style={{ width: rightPanelWidth }}
            className="flex min-h-0 shrink-0 flex-col overflow-hidden border-l border-border/60 bg-panel"
          >
            {rightPanel}
          </aside>
        ) : null}
      </div>
      {statusBar}
    </div>
  );
}
