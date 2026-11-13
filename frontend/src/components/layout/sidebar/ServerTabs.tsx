import { clsx } from 'clsx';
import { Check, ChevronDown, Link2, Plus, QrCode, Settings2 } from 'lucide-react';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Menu, MenuItem, MenuLabel, MenuSeparator } from '../../ui/Menu';
import { overflowFades, shortcutLabel, type ServerTab, type TabStatus } from './serverTabModel';

const DOT: Record<TabStatus, string> = {
  connected: 'bg-success',
  connecting: 'bg-warn pulse-dot',
  error: 'bg-danger',
  idle: 'bg-faint/60',
};

export function StatusDot({ status, className }: { status: TabStatus; className?: string }) {
  return <span aria-hidden className={clsx('h-1.5 w-1.5 shrink-0 rounded-full', DOT[status], className)} />;
}

/**
 * Desktop server switcher: one compact pill per configured server, scrolling
 * horizontally (with fade edges) when they do not fit, plus a trailing menu
 * with every server and the add / pair / manage actions.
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
  const scroller = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLButtonElement>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const [fades, setFades] = useState({ left: false, right: false });

  const measure = () => {
    const el = scroller.current;
    if (el) setFades(overflowFades(el.scrollLeft, el.scrollWidth, el.clientWidth));
  };

  useLayoutEffect(measure, [tabs.length]);
  useEffect(() => {
    const el = scroller.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  // Keep the active tab visible (e.g. after switching from the menu or by shortcut).
  const activeId = tabs.find((t) => t.active)?.id;
  useEffect(() => {
    scroller.current?.querySelector<HTMLElement>('[aria-selected="true"]')?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  }, [activeId]);

  const pick = (run: () => void) => () => {
    setMenuOpen(false);
    run();
  };

  return (
    <div className={clsx('flex items-center gap-0.5 px-2 pt-2', className)}>
      <div className="relative min-w-0 flex-1">
        <div
          ref={scroller}
          role="tablist"
          aria-label="Servers"
          className="no-scrollbar flex items-center gap-0.5 overflow-x-auto"
          onScroll={measure}
          onWheel={(event) => {
            const el = scroller.current;
            if (el && event.deltaY !== 0 && Math.abs(event.deltaY) > Math.abs(event.deltaX)) el.scrollLeft += event.deltaY;
          }}
        >
          {tabs.map((tab) => (
            <button
              key={tab.id}
              type="button"
              role="tab"
              aria-selected={tab.active}
              title={tab.title}
              onClick={() => !tab.active && onSelect(tab.id)}
              className={clsx(
                'relative flex h-7 min-w-0 max-w-[132px] shrink-0 items-center gap-1.5 rounded-md px-2.5 text-[12px] transition-colors',
                tab.active ? 'bg-raised font-medium text-fg' : 'text-muted hover:bg-raised/60 hover:text-fg',
              )}
            >
              <StatusDot status={tab.status} />
              <span className="truncate">{tab.name}</span>
              {tab.relay && <Link2 className="h-3 w-3 shrink-0 text-faint" aria-label="via relay" />}
              {tab.active && <span aria-hidden className="absolute inset-x-2.5 -bottom-px h-[2px] rounded-full bg-accent" />}
            </button>
          ))}
        </div>
        <Fade side="left" visible={fades.left} />
        <Fade side="right" visible={fades.right} />
      </div>
      <button
        ref={menuRef}
        type="button"
        aria-label="All servers"
        title="All servers"
        aria-haspopup="menu"
        aria-expanded={menuOpen}
        onClick={() => setMenuOpen((open) => !open)}
        className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-faint transition-colors hover:bg-raised hover:text-fg"
      >
        <ChevronDown className="h-3.5 w-3.5" />
      </button>
      {menuOpen && (
        <Menu anchorRef={menuRef} onClose={() => setMenuOpen(false)} label="Servers" width={248}>
          <MenuLabel>Servers</MenuLabel>
          {tabs.map((tab) => (
            <MenuItem key={tab.id} icon={<StatusDot status={tab.status} />} onSelect={pick(() => !tab.active && onSelect(tab.id))}>
              <span className="flex min-w-0 items-center gap-2">
                <span className={clsx('truncate', tab.active && 'font-medium')}>{tab.name}</span>
                {tab.relay && <Link2 className="h-3 w-3 shrink-0 text-faint" aria-label="via relay" />}
                <span className="ml-auto flex shrink-0 items-center gap-1.5 text-xs text-faint">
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

function Fade({ side, visible }: { side: 'left' | 'right'; visible: boolean }) {
  return (
    <span
      aria-hidden
      className={clsx(
        'pointer-events-none absolute inset-y-0 w-8 from-surface to-surface/0 transition-opacity',
        side === 'left' ? 'left-0 bg-gradient-to-r' : 'right-0 bg-gradient-to-l',
        visible ? 'opacity-100' : 'opacity-0',
      )}
    />
  );
}
