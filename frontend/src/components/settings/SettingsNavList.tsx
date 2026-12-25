import { clsx } from 'clsx';
import type { ReactNode } from 'react';
import type { SettingsNavGroup } from './SettingsShell';

export interface SettingsNavListProps<Id extends string> {
  label: string;
  groups: SettingsNavGroup<Id>[];
  activeId: Id;
  onSelect: (id: Id) => void;
  emptyNav?: ReactNode;
}

/** Grouped vertical section list: the desktop sidebar and the phone menu. */
export function SettingsNavList<Id extends string>(p: SettingsNavListProps<Id>) {
  return (
    <nav aria-label={p.label} className="scroll-thin flex min-h-0 flex-1 flex-col overflow-y-auto px-2 pb-3">
      {p.groups.map((group, groupIndex) => (
        <div
          key={group.heading ?? `group-${groupIndex}`}
          className={clsx('flex flex-col gap-0.5', group.heading ? 'mt-2.5' : groupIndex > 0 ? 'mt-2' : 'mt-1')}
        >
          {group.heading ? (
            <div className="px-3 pt-1 pb-1 text-[10.5px] font-semibold tracking-[0.06em] text-faint uppercase">
              {group.heading}
            </div>
          ) : null}
          {group.items.map((item) => {
            const Icon = item.icon;
            const active = p.activeId === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => p.onSelect(item.id)}
                aria-current={active ? 'page' : undefined}
                className={clsx(
                  'group relative flex shrink-0 items-center gap-2.5 rounded-lg px-2.5 py-1.5 text-left text-[13px] transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/60 max-md:min-h-11 max-md:text-[14px]',
                  active
                    ? 'bg-fg/[0.08] font-medium text-fg ring-1 ring-fg/[0.06]'
                    : 'text-muted hover:bg-fg/[0.04] hover:text-fg',
                )}
              >
                {active ? (
                  <span
                    aria-hidden="true"
                    className="absolute top-1/2 left-0 h-4 w-[2px] -translate-y-1/2 rounded-r-full bg-accent"
                  />
                ) : null}
                <span
                  aria-hidden="true"
                  className={clsx(
                    'flex h-6 w-6 shrink-0 items-center justify-center rounded-md transition-all duration-150',
                    item.iconClass,
                    active ? 'ring-1 shadow-xs' : 'opacity-90 group-hover:opacity-100 group-hover:ring-1',
                  )}
                >
                  <Icon className="h-3.5 w-3.5" strokeWidth={active ? 2.1 : 1.8} />
                </span>
                <span className="truncate">{item.label}</span>
                {item.badge ? <span className="ml-auto shrink-0">{item.badge}</span> : null}
              </button>
            );
          })}
        </div>
      ))}
      {p.groups.length === 0 ? p.emptyNav : null}
    </nav>
  );
}
