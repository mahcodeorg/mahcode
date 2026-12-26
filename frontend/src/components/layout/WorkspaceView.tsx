import { useRef, type ReactNode } from 'react';
import type { SessionRecord } from '../../api/types';
import type { WorkspaceRecord } from '../../api/workspaces';
import type { ConnectionState } from '../../api/ws';
import { sidebarSwipeGuard } from '../../lib/drawerSwipeGuard';
import { SlideDrawer } from '../ui/SlideDrawer';
import { AppShell } from '../shell/AppShell';
import { HeaderBar } from '../shell/HeaderBar';
import { SidebarResizer } from './SidebarResizer';
import { ShellStatusBar, type StatusBarExtras } from './ShellStatusBar';

export interface WorkspaceViewProps {
  desktop: boolean;
  sidebarOpen: boolean;
  sidebarWidth: number;
  onResizeSidebar: (width: number | null, persist?: boolean) => void;
  drawerOpen: boolean;
  onOpenDrawer: () => void;
  onCloseDrawer: () => void;
  rightPanelOpen: boolean;
  rightPanelWidth: number;
  statusBarVisible: boolean;
  title: string;
  subtitle?: string;
  connection: ConnectionState;
  serverName: string;
  statusExtras?: StatusBarExtras;
  version: string;
  sessions: readonly SessionRecord[];
  activeWorkspace: WorkspaceRecord | null;
  /** Far-left vertical icon rail (desktop only). */
  rail?: ReactNode;
  sidebar: ReactNode;
  main: ReactNode;
  rightPanel: ReactNode;
  onToggleSidebar: () => void;
  onToggleRightPanel: () => void;
  onOpenPalette: () => void;
  /** Pinned-session chip strip shown in the desktop header. */
  pinned?: ReactNode;
  /** The tab strip carries the window controls, so the header row is dropped. */
  headerInTabs?: boolean;
}

/**
 * Layout of the live workspace: `AppShell` on desktop (header, sidebar, main,
 * review panel, status bar) and a slide-over drawer below 900 px.
 */
export function WorkspaceView(p: WorkspaceViewProps) {
  const phoneRef = useRef<HTMLDivElement>(null);
  if (!p.desktop) {
    return (
      <div ref={phoneRef} className="app-shell flex overflow-hidden">
        <main className="flex min-w-0 flex-1 flex-col">{p.main}</main>
        <SlideDrawer
          open={p.drawerOpen}
          onOpen={p.onOpenDrawer}
          onClose={p.onCloseDrawer}
          swipeArea={phoneRef}
          swipeGuard={sidebarSwipeGuard}
          unmountWhenClosed
          className="kb-fit fixed inset-0 z-drawer"
          panelClassName="w-[92vw] max-w-[480px] border-r border-border/60 bg-panel shadow-floating"
          panelStyle={{ paddingLeft: 'var(--safe-left)' }}
        >
          {p.sidebar}
        </SlideDrawer>
      </div>
    );
  }
  return (
    <AppShell
      header={
        p.headerInTabs ? undefined : <HeaderBar
          title={p.title}
          subtitle={p.subtitle}
          sidebarOpen={p.sidebarOpen}
          rightPanelOpen={p.rightPanelOpen}
          onToggleSidebar={p.onToggleSidebar}
          onToggleRightPanel={p.rightPanel ? p.onToggleRightPanel : undefined}
          onOpenPalette={p.onOpenPalette}
          pinned={p.pinned}
        />
      }
      rail={p.rail}
      sidebar={
        <div className="relative flex h-full min-h-0 w-full">
          {p.sidebar}
          <SidebarResizer width={p.sidebarWidth} onResize={p.onResizeSidebar} />
        </div>
      }
      sidebarOpen={p.sidebarOpen}
      sidebarWidth={p.sidebarWidth}
      main={p.main}
      rightPanel={p.rightPanel}
      rightPanelOpen={p.rightPanelOpen}
      rightPanelWidth={p.rightPanelWidth}
      statusBar={
        p.statusBarVisible ? (
          <ShellStatusBar
            connection={p.connection}
            serverName={p.serverName}
            version={p.version}
            sessions={p.sessions}
            workspace={p.activeWorkspace}
            extras={p.statusExtras}
          />
        ) : undefined
      }
    />
  );
}
