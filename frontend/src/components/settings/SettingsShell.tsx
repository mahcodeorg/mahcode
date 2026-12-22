import { clsx } from 'clsx';
import { X, type LucideIcon } from 'lucide-react';
import {
  useEffect,
  useMemo,
  type FormEventHandler,
  type KeyboardEvent,
  type ReactNode,
} from 'react';
import { createPortal } from 'react-dom';
import { IconButton } from '../ui/primitives';

export interface SettingsNavItem<Id extends string = string> {
  id: Id;
  label: string;
  icon: LucideIcon;
  /** Theme-aware soft tinted background + foreground classes for the icon tile. */
  iconClass: string;
  badge?: ReactNode;
}

export interface SettingsNavGroup<Id extends string = string> {
  heading?: string;
  items: SettingsNavItem<Id>[];
}

export interface SettingsShellProps<Id extends string = string> {
  ariaLabel: string;
  /** Optional accessible label for the sidebar `<nav>`; defaults to `${ariaLabel} sections`. */
  navAriaLabel?: string;
  header: ReactNode;
  groups: SettingsNavGroup<Id>[];
  activeId: Id;
  onSelect: (id: Id) => void;
  onClose: () => void;
  /** When true, Escape, backdrop click, and close buttons are disabled. */
  closeDisabled?: boolean;
  /** Optional top slot inside the sidebar (e.g. search filter input). */
  sidebarTop?: ReactNode;
  sidebarWidth?: 'sm' | 'md';
  size?: 'default' | 'compact';
  /** Rendered when `groups` is empty. */
  emptyNav?: ReactNode;
  onNavKeyDown?: (event: KeyboardEvent<HTMLElement>) => void;
  /** Explicit eyebrow node rendered above the scrolling section content. */
  sectionEyebrow?: ReactNode;
  /** Automatically render a colored icon tile + heading/label eyebrow for the active item. */
  showEyebrow?: boolean;
  /** Optional sticky footer bar below the scrolling content pane. */
  footer?: ReactNode;
  /** Max-width / spacing override for the inner animated content container. */
  contentClassName?: string;
  /** When provided, the dialog panel renders as a `<form>` so footer submit buttons work natively. */
  onSubmit?: FormEventHandler<HTMLFormElement>;
  children: ReactNode;
}

const SIZE_CLASSES: Record<'default' | 'compact', string> = {
  default: 'sm:h-[min(780px,86vh)] sm:max-w-[1040px]',
  compact: 'sm:h-[min(660px,82vh)] sm:max-w-[880px]',
};

const SIDEBAR_WIDTH_CLASSES: Record<'sm' | 'md', string> = {
  sm: 'md:w-56',
  md: 'md:w-60',
};

/**
 * Shared floating tonal settings modal shell:
 * - centered `sm:rounded-2xl` dialog over a soft blurred backdrop
 * - subtle tinted left sidebar with colored icon tiles + active pill & accent bar
 * - responsive horizontal scrollable tabs on narrow screens
 * - scrolling content pane with colored section eyebrow and enter transition
 * - optional sticky tonal footer bar
 */
export function SettingsShell<Id extends string = string>({
  ariaLabel,
  navAriaLabel,
  header,
  groups,
  activeId,
  onSelect,
  onClose,
  closeDisabled = false,
  sidebarTop,
  sidebarWidth = 'md',
  size = 'default',
  emptyNav,
  onNavKeyDown,
  sectionEyebrow,
  showEyebrow = false,
  footer,
  contentClassName = 'max-w-[760px]',
  onSubmit,
  children,
}: SettingsShellProps<Id>) {
  const activeMeta = useMemo(() => {
    for (const group of groups) {
      const item = group.items.find((entry) => entry.id === activeId);
      if (item) return { heading: group.heading, item };
    }
    return null;
  }, [groups, activeId]);

  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (event.key === 'Escape' && !closeDisabled) onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose, closeDisabled]);

  const resolvedEyebrow =
    sectionEyebrow !== undefined
      ? sectionEyebrow
      : showEyebrow && activeMeta ? (
          <div className="mb-3 flex items-center gap-2 text-[11px] font-medium text-faint">
            <span
              aria-hidden="true"
              className={clsx(
                'flex h-5 w-5 shrink-0 items-center justify-center rounded-md ring-1',
                activeMeta.item.iconClass,
              )}
            >
              <activeMeta.item.icon className="h-3 w-3" strokeWidth={2} />
            </span>
            <span className="tracking-[0.06em] uppercase">
              {activeMeta.heading ?? activeMeta.item.label}
            </span>
          </div>
        ) : null;

  const panelClass = clsx(
    'relative flex h-full w-full flex-col overflow-hidden bg-panel shadow-2xl ring-1 ring-fg/[0.08] sm:rounded-2xl md:flex-row',
    SIZE_CLASSES[size],
  );

  const panelContent = (
    <>
      <aside
        className={clsx(
          'flex shrink-0 flex-col border-b border-fg/[0.06] bg-fg/[0.02] md:border-r md:border-b-0',
          SIDEBAR_WIDTH_CLASSES[sidebarWidth],
        )}
        onKeyDown={onNavKeyDown}
      >
        <div className="flex items-center justify-between gap-2 px-4 pt-4 pb-2.5">
          <div className="min-w-0 flex-1">{header}</div>
          <IconButton
            label={`Close ${ariaLabel.toLowerCase()}`}
            onClick={onClose}
            disabled={closeDisabled}
            className="md:hidden"
          >
            <X className="h-4 w-4" />
          </IconButton>
        </div>

        {sidebarTop ? <div className="hidden px-3 pb-2.5 md:block">{sidebarTop}</div> : null}

        <nav
          aria-label={navAriaLabel ?? `${ariaLabel} sections`}
          className="scroll-thin flex gap-1 overflow-x-auto px-2 pb-2 md:flex-1 md:flex-col md:gap-0 md:overflow-x-visible md:overflow-y-auto md:pb-3"
        >
          {groups.map((group, groupIndex) => (
            <div
              key={group.heading ?? `group-${groupIndex}`}
              className={clsx(
                'flex gap-1 md:flex-col md:gap-0.5',
                group.heading ? 'md:mt-2.5' : groupIndex > 0 ? 'md:mt-2' : 'md:mt-1',
              )}
            >
              {group.heading ? (
                <div className="hidden px-3 pt-1 pb-1 text-[10.5px] font-semibold tracking-[0.06em] text-faint uppercase md:block">
                  {group.heading}
                </div>
              ) : null}
              {group.items.map((item) => {
                const Icon = item.icon;
                const active = activeId === item.id;
                return (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => onSelect(item.id)}
                    aria-current={active ? 'page' : undefined}
                    className={clsx(
                      'group relative flex shrink-0 items-center gap-2.5 rounded-lg px-2.5 py-1.5 text-left text-[13px] transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/60',
                      active
                        ? 'bg-fg/[0.08] font-medium text-fg ring-1 ring-fg/[0.06]'
                        : 'text-muted hover:bg-fg/[0.04] hover:text-fg',
                    )}
                  >
                    {active ? (
                      <span
                        aria-hidden="true"
                        className="absolute top-1/2 left-0 hidden h-4 w-[2px] -translate-y-1/2 rounded-r-full bg-accent md:block"
                      />
                    ) : null}
                    <span
                      aria-hidden="true"
                      className={clsx(
                        'flex h-6 w-6 shrink-0 items-center justify-center rounded-md transition-all duration-150',
                        item.iconClass,
                        active
                          ? 'ring-1 shadow-xs'
                          : 'opacity-90 group-hover:opacity-100 group-hover:ring-1',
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
          {groups.length === 0 ? emptyNav : null}
        </nav>
      </aside>

      <div className="relative flex min-h-0 min-w-0 flex-1 flex-col">
        <button
          type="button"
          aria-label="Close"
          onClick={onClose}
          disabled={closeDisabled}
          title="Close (Esc)"
          className="absolute top-4 right-4 z-10 hidden h-8 w-8 items-center justify-center rounded-full bg-fg/[0.05] text-muted transition-colors hover:bg-fg/[0.1] hover:text-fg disabled:opacity-50 md:inline-flex"
        >
          <X className="h-4 w-4" />
        </button>

        <div
          className="scroll-thin min-h-0 flex-1 overflow-y-auto px-5 py-6 md:px-10 md:py-8"
          data-settings-scroll
          data-section={activeId}
        >
          <div key={activeId} className={clsx('settings-section-enter mx-auto w-full', contentClassName)}>
            {resolvedEyebrow}
            {children}
          </div>
        </div>

        {footer ? (
          <div className="flex shrink-0 items-center justify-end gap-2 border-t border-fg/[0.06] bg-fg/[0.015] px-5 py-3.5 md:px-8">
            {footer}
          </div>
        ) : null}
      </div>
    </>
  );

  const body = (
    <div
      className="fixed inset-0 z-modal flex items-center justify-center sm:p-6 lg:p-10"
      role="dialog"
      aria-modal="true"
      aria-label={ariaLabel}
    >
      <button
        type="button"
        aria-label="Close dialog"
        disabled={closeDisabled}
        className="absolute inset-0 hidden cursor-default bg-black/55 backdrop-blur-sm sm:block"
        onClick={onClose}
      />
      {onSubmit ? (
        <form onSubmit={onSubmit} className={panelClass}>
          {panelContent}
        </form>
      ) : (
        <div className={panelClass}>{panelContent}</div>
      )}
    </div>
  );

  if (typeof document === 'undefined') return body;
  return createPortal(body, document.body);
}
