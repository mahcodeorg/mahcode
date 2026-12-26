import { clsx } from 'clsx';
import { X, type LucideIcon } from 'lucide-react';
import {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  type FormEventHandler,
  type KeyboardEvent,
  type ReactNode,
} from 'react';
import { createPortal } from 'react-dom';
import { useMediaQuery } from '../../workspace/useMediaQuery';
import { useCoarsePointer, useVisualViewport } from '../terminal/useVisualViewport';
import { SlideDrawer } from '../ui/SlideDrawer';
import { SettingsNavList } from './SettingsNavList';
import { SettingsPhoneHeader } from './SettingsPhoneHeader';
import { useSettingsMenu } from './useSettingsMenu';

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
  /** Small line above the phone title; defaults to `ariaLabel`. */
  phoneContext?: string;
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
  default: 'sm:h-[max(min(780px,86vh),70vh)] sm:max-w-[1040px]',
  compact: 'sm:h-[min(660px,82vh)] sm:max-w-[880px]',
};

const SIDEBAR_WIDTH_CLASSES: Record<'sm' | 'md', string> = {
  sm: 'md:w-56',
  md: 'md:w-60',
};

/** Below Tailwind's `md`, the sidebar becomes a slide-in menu. */
const WIDE_QUERY = '(min-width: 768px)';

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
  phoneContext,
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

  const phone = !useMediaQuery(WIDE_QUERY);
  const menu = useSettingsMenu(phone);
  const panelId = useId();
  const panelRef = useRef<HTMLElement | null>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  // A filterable list keeps its button even when the filter leaves one match.
  const hasMenu = sidebarTop != null || groups.reduce((n, group) => n + group.items.length, 0) > 1;
  const menuOpen = phone && menu.open;
  // iOS overlays the keyboard: fit the dialog to what is left so the footer stays visible.
  const coarse = useCoarsePointer();
  const viewport = useVisualViewport(phone && coarse);
  const keyboardBox = viewport?.keyboardOpen ? viewport : null;

  const { hide } = menu;
  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      if (menuOpen) hide();
      else if (!closeDisabled) onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose, closeDisabled, menuOpen, hide]);

  // A phone shows one section at a time: each starts from the top.
  useLayoutEffect(() => {
    if (phone && scrollRef.current) scrollRef.current.scrollTop = 0;
  }, [phone, activeId]);

  const resolvedEyebrow = phone
    ? null
    : sectionEyebrow !== undefined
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
  const closeLabel = `Close ${ariaLabel.toLowerCase()}`;
  const navLabel = navAriaLabel ?? `${ariaLabel} sections`;

  const sidebar = phone ? (
    <SettingsPhoneHeader
      context={phoneContext ?? ariaLabel}
      title={activeMeta?.item.label ?? ariaLabel}
      menu={
        hasMenu
          ? {
              open: menu.open,
              panelId,
              buttonRef: menu.buttonRef,
              onOpen: menu.show,
              hint: menu.hint,
              onDismissHint: menu.dismissHint,
            }
          : undefined
      }
      closeLabel={closeLabel}
      closeDisabled={closeDisabled}
      onClose={onClose}
    />
  ) : (
    <aside
      className={clsx('flex shrink-0 flex-col border-r border-fg/[0.06] bg-fg/[0.02]', SIDEBAR_WIDTH_CLASSES[sidebarWidth])}
      onKeyDown={onNavKeyDown}
    >
      <div className="px-4 pt-4 pb-2.5">{header}</div>
      {sidebarTop ? <div className="px-3 pb-2.5">{sidebarTop}</div> : null}
      <SettingsNavList label={navLabel} groups={groups} activeId={activeId} onSelect={onSelect} emptyNav={emptyNav} />
    </aside>
  );

  const panelContent = (
    <>
      {sidebar}

      <div className="relative flex min-h-0 min-w-0 flex-1 flex-col" inert={menuOpen}>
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
          ref={scrollRef}
          className={clsx(
            'scroll-thin min-h-0 flex-1 overflow-y-auto overscroll-contain px-4 py-5 md:px-10 md:py-8',
            // The phone title bar already names the section.
            phone && '[&_[data-section-title]]:sr-only',
            phone && !footer && 'pb-[calc(1.25rem+var(--safe-bottom))]',
          )}
          data-settings-scroll
          data-section={activeId}
        >
          <div key={activeId} className={clsx('settings-section-enter mx-auto w-full', contentClassName)}>
            {resolvedEyebrow}
            {children}
          </div>
        </div>

        {footer ? (
          <div className="flex shrink-0 flex-wrap items-center justify-end gap-2 border-t border-fg/[0.06] bg-fg/[0.015] px-4 py-3 max-md:pb-[calc(0.75rem+var(--safe-bottom))] max-md:[&_button]:min-h-11 md:px-8 md:py-3.5">
            {footer}
          </div>
        ) : null}
      </div>

      {phone && hasMenu ? (
        <SlideDrawer
          open={menu.open}
          onOpen={menu.show}
          onClose={() => menu.hide()}
          swipeArea={panelRef}
          className="absolute inset-0 z-drawer overflow-hidden"
          panelClassName={clsx('w-[84%] max-w-[320px] flex-col border-r border-fg/[0.08] bg-panel', menu.open && 'shadow-floating')}
          panelId={panelId}
          panelRef={menu.panelRef}
        >
          <div className="px-4 pt-[calc(1rem+var(--safe-top))] pb-3">{header}</div>
          {sidebarTop ? (
            <div className="px-3 pb-1 [&_input]:min-h-11 [&_input]:text-base">{sidebarTop}</div>
          ) : null}
          <div className="flex min-h-0 flex-1 flex-col pb-[var(--safe-bottom)]">
            <SettingsNavList
              label={navLabel}
              groups={groups}
              activeId={activeId}
              // Switch once the menu's history entry is gone, so the new section's URL stays.
              onSelect={(id) => menu.hide(() => onSelect(id))}
              emptyNav={emptyNav}
            />
          </div>
        </SlideDrawer>
      ) : null}
    </>
  );

  const body = (
    <div
      className="fixed inset-0 z-modal flex items-center justify-center sm:p-6 lg:p-10"
      style={keyboardBox ? { top: keyboardBox.top, height: keyboardBox.height, bottom: 'auto' } : undefined}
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
        <form ref={(node) => void (panelRef.current = node)} onSubmit={onSubmit} className={panelClass}>
          {panelContent}
        </form>
      ) : (
        <div ref={(node) => void (panelRef.current = node)} className={panelClass}>
          {panelContent}
        </div>
      )}
    </div>
  );

  if (typeof document === 'undefined') return body;
  return createPortal(body, document.body);
}
