import { clsx } from 'clsx';
import { ChevronsDownUp, ChevronsUpDown, Copy, Folder, FolderOpen, MoreHorizontal, Plus, SquarePen } from 'lucide-react';
import { useRef, useState } from 'react';
import { GROUP_LIMIT, type ProjectGroupModel } from '../../../session/sidebarModel';
import { Menu, MenuItem, MenuSeparator } from '../../ui/Menu';
import { Spinner } from '../../ui/primitives';
import type { RowHandlers } from './rowHandlers';
import { SessionRow } from './SessionRow';

export function ProjectGroup({
  group,
  collapsed,
  activeId,
  handlers,
  creating,
  onToggleCollapsed,
  onToggleSeeAll,
  onNewSession,
  onCopyPath,
}: {
  group: ProjectGroupModel;
  collapsed: boolean;
  activeId: string | null;
  handlers: RowHandlers;
  creating: boolean;
  onToggleCollapsed: () => void;
  onToggleSeeAll: () => void;
  onNewSession: () => void;
  onCopyPath: () => void;
}) {
  const [menuOpen, setMenuOpen] = useState(false);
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
    <li className="mt-1">
      <div className={clsx('group/proj relative flex items-center rounded-lg transition-colors', menuOpen ? 'bg-raised/60' : 'hover:bg-raised/60')}>
        <button
          type="button"
          onClick={onToggleCollapsed}
          aria-expanded={!collapsed}
          aria-controls={listId}
          title={project.path || project.name}
          className={clsx(
            'flex min-h-[44px] min-w-0 flex-1 items-center gap-2 rounded-lg pl-2 pr-3 text-left text-sm text-muted transition-colors hover:text-fg can-hover:min-h-[34px]',
            'touch:pr-20 can-hover:group-focus-within/proj:pr-16 can-hover:group-hover/proj:pr-16',
            menuOpen && 'can-hover:pr-16',
          )}
        >
          {collapsed ? <Folder className="h-4 w-4 shrink-0" /> : <FolderOpen className="h-4 w-4 shrink-0" />}
          <span className="truncate font-medium">{project.name}</span>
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
        </Menu>
      )}
      {!collapsed && (
        <ul id={listId} className="mt-0.5 space-y-px">
          {group.visible.map((session) => (
            <SessionRow key={session.id} session={session} active={session.id === activeId} handlers={handlers} />
          ))}
          {group.total === 0 && <li className="py-1.5 pl-7 text-xs text-faint">No sessions</li>}
          {(group.hidden > 0 || (group.showingAll && group.total > GROUP_LIMIT)) && (
            <li>
              <button
                type="button"
                onClick={onToggleSeeAll}
                className="flex min-h-[40px] w-full items-center rounded-lg pl-7 text-left text-xs text-muted transition-colors hover:bg-raised/60 hover:text-fg can-hover:min-h-[30px]"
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
      className="inline-flex h-9 w-9 items-center justify-center rounded-md text-muted transition-colors hover:bg-border/60 hover:text-fg disabled:opacity-60 can-hover:h-7 can-hover:w-7"
    >
      {children}
    </button>
  );
}
