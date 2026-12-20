import type { ReactNode } from 'react';

export interface AppShellProps {
  header?: ReactNode;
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
 * Composable desktop workspace shell (§5.1). Exposes `header`, `sidebar`,
 * `main`, `rightPanel`, and `statusBar` slots so E5 (tabs/splits), E7 (review
 * panel), and E8 (palette/multi-host) plug in independently.
 */
export function AppShell({
  header,
  sidebar,
  main,
  rightPanel,
  statusBar,
  sidebarOpen = true,
  sidebarWidth = 280,
  rightPanelOpen = false,
  rightPanelWidth = 420,
}: AppShellProps) {
  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden bg-white text-neutral-950 dark:bg-[#0a0a0a] dark:text-[#f0f0f0]">
      {header}
      <div className="flex min-h-0 flex-1 overflow-hidden">
        {sidebar && sidebarOpen ? (
          <aside
            aria-label="Sidebar"
            style={{ width: sidebarWidth }}
            className="flex min-h-0 shrink-0 flex-col overflow-hidden border-r border-neutral-200 bg-neutral-100 dark:border-white/[0.07] dark:bg-[#2a2a2a]"
          >
            {sidebar}
          </aside>
        ) : null}

        <main className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-white dark:bg-[#171717]">
          {main}
        </main>

        {rightPanel && rightPanelOpen ? (
          <aside
            aria-label="Review panel"
            style={{ width: rightPanelWidth }}
            className="flex min-h-0 shrink-0 flex-col overflow-hidden border-l border-neutral-200 bg-white dark:border-white/[0.07] dark:bg-[#171717]"
          >
            {rightPanel}
          </aside>
        ) : null}
      </div>
      {statusBar}
    </div>
  );
}
