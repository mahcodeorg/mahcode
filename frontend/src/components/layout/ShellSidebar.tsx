import type { ReactNode } from 'react';
import { WorkspaceSidebar, type WorkspaceSidebarProps } from '../sidebar/WorkspaceSidebar';
import { SidebarFooter, type SidebarFooterProps } from './SidebarFooter';

/** Sidebar slot content: server tabs, the workspace tree, and the footer entry points. */
export function ShellSidebar({
  serverTabs,
  tree,
  hostRow,
  footer,
}: {
  serverTabs?: ReactNode;
  tree: WorkspaceSidebarProps;
  /** Add/pair/manage row shown instead of the server tabs when host headers render. */
  hostRow?: ReactNode;
  footer: SidebarFooterProps;
}) {
  return (
    <div className="flex h-full min-h-0 w-full flex-col">
      {serverTabs}
      <div className="min-h-0 flex-1">
        <WorkspaceSidebar {...tree} />
      </div>
      {hostRow}
      <SidebarFooter {...footer} />
    </div>
  );
}
