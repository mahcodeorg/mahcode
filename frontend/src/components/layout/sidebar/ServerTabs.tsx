import { clsx } from 'clsx';
import { Check, ChevronsUpDown, Link2, Plus, QrCode, Settings2 } from 'lucide-react';
import { useRef, useState } from 'react';
import { Menu, MenuItem, MenuLabel, MenuSeparator } from '../../ui/Menu';
import { shortcutLabel, type ServerTab, type TabStatus } from './serverTabModel';

const DOT: Record<TabStatus, string> = {
  connected: 'bg-success',
  connecting: 'bg-warn pulse-dot',
  error: 'bg-danger',
  idle: 'bg-faint/60',
};

export function StatusDot({ status, className }: { status: TabStatus; className?: string }) {
  return <span aria-hidden className={clsx('h-1.5 w-1.5 shrink-0 rounded-full', DOT[status], className)} />;
}

export function ConnectionKindBadge({ relay }: { relay: boolean }) {
  if (relay) {
    return (
      <span
        className="inline-flex shrink-0 items-center gap-1 rounded bg-accent/12 px-1.5 py-0.5 text-[10px] font-medium text-accent"
        aria-label="via relay"
      >
        <Link2 className="h-2.5 w-2.5 shrink-0" aria-hidden />
        Relay
      </span>
    );
  }
  return (
    <span className="inline-flex shrink-0 items-center rounded border border-border/70 bg-bg/70 px-1.5 py-0.5 text-[10px] font-medium text-muted">
      Local
    </span>
  );
}

/**
 * Full-width host switcher at the top of the sidebar: displays the active
 * machine name without tight tab truncation, a clear Local vs. Relay badge,
 * and a dropdown menu with every configured server plus add / pair / manage.
 */
export function ServerTabs({
  tabs,
  mac,
  onSelect,
  onAddServer,
  onPair,
  onManage,
  className,
}: {
  tabs: ServerTab[];
  mac: boolean;
  onSelect: (id: string) => void;
  onAddServer: () => void;
  onPair: () => void;
  onManage: () => void;
  className?: string;
}) {
  const menuRef = useRef<HTMLButtonElement>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const activeTab = tabs.find((t) => t.active) ?? tabs[0];

  const pick = (run: () => void) => () => {
    setMenuOpen(false);
    run();
  };

  if (!activeTab) return null;

  return (
    <div className={clsx('w-full px-2 pt-2', className)}>
      <button
        ref={menuRef}
        type="button"
        aria-label={`All servers · ${activeTab.name}`}
        title={activeTab.title}
        aria-haspopup="menu"
        aria-expanded={menuOpen}
        onClick={() => setMenuOpen((open) => !open)}
        className="flex min-h-[38px] w-full min-w-0 items-center gap-2 rounded-lg border border-border/70 bg-raised/60 px-2.5 py-1.5 text-left transition-colors hover:bg-raised can-hover:min-h-[32px]"
      >
        <StatusDot status={activeTab.status} />
        <span className="min-w-0 flex-1 truncate text-[13px] font-medium text-fg">{activeTab.name}</span>
        <ConnectionKindBadge relay={activeTab.relay} />
        <ChevronsUpDown className="h-3.5 w-3.5 shrink-0 text-faint" aria-hidden />
      </button>
      {menuOpen && (
        <Menu anchorRef={menuRef} onClose={() => setMenuOpen(false)} label="Servers" width={264}>
          <MenuLabel>Servers</MenuLabel>
          {tabs.map((tab) => (
            <MenuItem key={tab.id} icon={<StatusDot status={tab.status} />} onSelect={pick(() => !tab.active && onSelect(tab.id))}>
              <span className="flex min-w-0 flex-1 items-center gap-2">
                <span className={clsx('min-w-0 flex-1 truncate', tab.active && 'font-medium')}>{tab.name}</span>
                <ConnectionKindBadge relay={tab.relay} />
                <span className="flex shrink-0 items-center gap-1.5 text-xs text-faint">
                  {tab.shortcut && shortcutLabel(tab.shortcut, mac)}
                  {tab.active && <Check className="h-3.5 w-3.5 text-muted" aria-label="current" />}
                </span>
              </span>
            </MenuItem>
          ))}
          <MenuSeparator />
          <MenuItem icon={<Plus className="h-4 w-4" />} onSelect={pick(onAddServer)}>
            Add server…
          </MenuItem>
          <MenuItem icon={<QrCode className="h-4 w-4" />} onSelect={pick(onPair)}>
            Pair via relay…
          </MenuItem>
          <MenuItem icon={<Settings2 className="h-4 w-4" />} onSelect={pick(onManage)}>
            Manage servers…
          </MenuItem>
        </Menu>
      )}
    </div>
  );
}
