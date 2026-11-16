import { clsx } from 'clsx';
import { ChevronsDownUp, ChevronsUpDown, Copy, Folder, FolderOpen, MoreHorizontal, Plus, SquarePen, Trash2 } from 'lucide-react';
import { useRef, useState, type MouseEvent } from 'react';
import type { ProjectSessionStats } from '../../../session/projectActions';
import { GROUP_LIMIT, type ProjectGroupModel } from '../../../session/sidebarModel';
import { Menu, MenuItem, MenuSeparator } from '../../ui/Menu';
import { Spinner } from '../../ui/primitives';
import { RemoveProjectDialog } from './RemoveProjectDialog';
import type { RowHandlers } from './rowHandlers';
import { SessionRow } from './SessionRow';

export function ProjectGroup({
  group,
  collapsed,
  activeId,
  selectedIds,
  onRowClick,
  onBulkDelete,
  handlers,
  creating,
  onToggleCollapsed,
  onToggleSeeAll,
  onNewSession,
  onCopyPath,
  stats,
  onRemove,
}: {
  group: ProjectGroupModel;
  collapsed: boolean;
  activeId: string | null;
  selectedIds?: ReadonlySet<string>;
  onRowClick?: (id: string, event: MouseEvent) => void;
  onBulkDelete?: () => void;
  handlers: RowHandlers;
  creating: boolean;
  onToggleCollapsed: () => void;
  onToggleSeeAll: () => void;
  onNewSession: () => void;
  onCopyPath: () => void;
  stats: ProjectSessionStats;
  /** Delete the project and its sessions; resolves true on success. */
  onRemove: () => Promise<boolean>;
}) {
  const [menuOpen, setMenuOpen] = useState(false);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const moreRef = useRef<HTMLButtonElement>(null);
  const { project } = group;
  const close = () => setMenuOpen(false);
  const pick = (action: () => void) => () => {
    close();
    moreRef.current?.focus();
    action();
  };
  const listId = `project-${project.id}`;

  return (
    <li className="mt-2">
      <div className={clsx('group/proj relative flex items-center rounded-md transition-colors', menuOpen ? 'bg-raised/60' : 'hover:bg-raised/60')}>
        <button
          type="button"
          onClick={onToggleCollapsed}
          aria-expanded={!collapsed}
          aria-controls={listId}
          title={project.path || project.name}
          className={clsx(
            'flex min-h-[40px] min-w-0 flex-1 items-center gap-2.5 rounded-md pl-2.5 pr-3 text-left text-[13px] text-muted transition-colors hover:text-fg can-hover:min-h-[30px]',
            'touch:pr-20 can-hover:group-focus-within/proj:pr-16 can-hover:group-hover/proj:pr-16',
            menuOpen && 'can-hover:pr-16',
          )}
        >
          {collapsed ? <Folder className="h-4 w-4 shrink-0" /> : <FolderOpen className="h-4 w-4 shrink-0" />}
          <span className="truncate">{project.name}</span>
        </button>
        <div
          className={clsx(
            'absolute right-1 top-1/2 flex -translate-y-1/2 items-center gap-0.5',
            'can-hover:opacity-0 can-hover:group-focus-within/proj:opacity-100 can-hover:group-hover/proj:opacity-100',
            (menuOpen || creating) && 'can-hover:opacity-100',
          )}
        >
          <HeaderAction label={`${project.name} actions`} onClick={() => setMenuOpen((open) => !open)} buttonRef={moreRef} expanded={menuOpen}>
            <MoreHorizontal className="h-4 w-4" />
          </HeaderAction>
          <HeaderAction label={`New session in ${project.name}`} onClick={onNewSession} disabled={creating}>
            {creating ? <Spinner className="h-3.5 w-3.5" /> : <Plus className="h-4 w-4" />}
          </HeaderAction>
        </div>
      </div>
      {menuOpen && (
        <Menu anchorRef={moreRef} onClose={close} label={`${project.name} actions`}>
          <MenuItem icon={<SquarePen className="h-4 w-4" />} onSelect={pick(onNewSession)}>
            New session
          </MenuItem>
          <MenuItem
            icon={collapsed ? <ChevronsUpDown className="h-4 w-4" /> : <ChevronsDownUp className="h-4 w-4" />}
            onSelect={pick(onToggleCollapsed)}
          >
            {collapsed ? 'Expand' : 'Collapse'}
          </MenuItem>
          {project.path && (
            <>
              <MenuSeparator />
              <MenuItem icon={<Copy className="h-4 w-4" />} onSelect={pick(onCopyPath)}>
                Copy path
              </MenuItem>
            </>
          )}
          <MenuSeparator />
          <MenuItem danger icon={<Trash2 className="h-4 w-4" />} onSelect={pick(() => setConfirmRemove(true))}>
            Remove project…
          </MenuItem>
        </Menu>
      )}
      {confirmRemove && (
        <RemoveProjectDialog project={project} stats={stats} onCancel={() => setConfirmRemove(false)} onConfirm={onRemove} />
      )}
      {!collapsed && (
        <ul id={listId} className="mt-0.5 space-y-px">
          {group.visible.map((session) => (
            <SessionRow
              key={session.id}
              session={session}
              active={session.id === activeId}
              selected={selectedIds?.has(session.id)}
              selectedCount={selectedIds?.size ?? 0}
              onRowClick={onRowClick}
              onBulkDelete={onBulkDelete}
              handlers={handlers}
            />
          ))}
          {group.total === 0 && <li className="py-1 pl-9 text-[13px] text-faint">No sessions</li>}
          {(group.hidden > 0 || (group.showingAll && group.total > GROUP_LIMIT)) && (
            <li>
              <button
                type="button"
                onClick={onToggleSeeAll}
                className="flex min-h-[40px] w-full items-center rounded-md pl-9 text-left text-[13px] text-faint transition-colors hover:bg-raised/60 hover:text-fg can-hover:min-h-[30px]"
              >
                {group.showingAll ? 'Show less' : `See all (${group.total})`}
              </button>
            </li>
          )}
        </ul>
      )}
    </li>
  );
}

function HeaderAction({
  label,
  onClick,
  children,
  disabled,
  expanded,
  buttonRef,
}: {
  label: string;
  onClick: () => void;
  children: React.ReactNode;
  disabled?: boolean;
  expanded?: boolean;
  buttonRef?: React.Ref<HTMLButtonElement>;
}) {
  return (
    <button
      ref={buttonRef}
      type="button"
      aria-label={label}
      title={label}
      disabled={disabled}
      aria-haspopup={expanded === undefined ? undefined : 'menu'}
      aria-expanded={expanded}
      onClick={onClick}
      className="inline-flex h-9 w-9 items-center justify-center rounded-md text-muted transition-colors hover:bg-border/60 hover:text-fg disabled:opacity-60 can-hover:h-6 can-hover:w-6"
    >
      {children}
    </button>
  );
}
