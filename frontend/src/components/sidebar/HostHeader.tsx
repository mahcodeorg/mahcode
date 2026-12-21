import { clsx } from 'clsx';
import { AlertTriangle, ChevronDown, ChevronRight, Link2, MoreHorizontal, Server } from 'lucide-react';
import { useRef, useState } from 'react';
import type { HostSection } from '../../sidebar/hostSections';
import { Menu, MenuItem } from '../ui/Menu';
import { Spinner } from '../ui/primitives';

export interface HostHeaderActions {
  onToggle: (hostId: string) => void;
  onConnect: (hostId: string) => void;
  onReconnect: (hostId: string) => void;
  onEdit: (hostId: string) => void;
  onRemove: (hostId: string) => void;
}

/** Host section header: icon, label + muted detail, count, health, collapse and a context menu (§5.2). */
export function HostHeader({ host, actions }: { host: HostSection; actions: HostHeaderActions }) {
  const menuRef = useRef<HTMLButtonElement>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const Chevron = host.collapsed ? ChevronRight : ChevronDown;
  const pick = (run: () => void) => () => {
    setMenuOpen(false);
    run();
  };
  return (
    <div
      className="group/host flex items-center gap-1 px-1"
      onContextMenu={(event) => {
        event.preventDefault();
        setMenuOpen(true);
      }}
    >
      <button
        type="button"
        aria-expanded={!host.collapsed}
        aria-label={`${host.label} host`}
        onClick={() => actions.onToggle(host.id)}
        title={host.error ?? undefined}
        className="flex min-w-0 flex-1 items-center gap-1.5 rounded px-0.5 py-1 text-left text-[12px] font-semibold text-fg transition-colors hover:bg-fg/5"
      >
        <Chevron size={12} className="shrink-0 text-muted" />
        <Server size={13} className={clsx('shrink-0', host.active ? 'text-accent' : 'text-muted')} />
        <span className="min-w-0 truncate">{host.label}</span>
        {host.detail ? <span className="min-w-0 truncate text-[11px] font-normal text-faint">{host.detail}</span> : null}
        {host.relay ? <Link2 size={10} className="shrink-0 text-faint" aria-label="via relay" /> : null}
        <span className="shrink-0 text-[10px] font-normal text-faint">{host.count}</span>
        {host.status === 'connecting' ? <Spinner className="h-3 w-3 shrink-0 text-warn" /> : null}
        {host.status === 'error' ? <AlertTriangle size={12} className="shrink-0 text-danger" aria-label="unreachable" /> : null}
      </button>
      {host.canConnect ? (
        <button
          type="button"
          onClick={() => actions.onConnect(host.id)}
          className="shrink-0 rounded border border-border px-1.5 py-0.5 text-[10px] text-muted hover:text-fg"
        >
          Connect
        </button>
      ) : null}
      <button
        ref={menuRef}
        type="button"
        aria-label={`${host.label} actions`}
        aria-haspopup="menu"
        onClick={() => setMenuOpen((open) => !open)}
        className="flex h-5 w-5 shrink-0 items-center justify-center rounded text-muted opacity-0 transition-opacity group-hover/host:opacity-100 hover:bg-fg/10 hover:text-fg focus:opacity-100"
      >
        <MoreHorizontal size={12} />
      </button>
      {menuOpen ? (
        <Menu anchorRef={menuRef} onClose={() => setMenuOpen(false)} label={`${host.label} menu`} width={192}>
          <MenuItem onSelect={pick(() => (host.canConnect ? actions.onConnect(host.id) : actions.onReconnect(host.id)))}>
            {host.canConnect ? 'Connect' : 'Reconnect'}
          </MenuItem>
          <MenuItem onSelect={pick(() => actions.onEdit(host.id))}>Edit server…</MenuItem>
          <MenuItem danger onSelect={pick(() => actions.onRemove(host.id))}>Remove</MenuItem>
        </Menu>
      ) : null}
    </div>
  );
}
