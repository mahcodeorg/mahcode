import { useCallback, useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { ArrowLeft, X } from 'lucide-react';
import type { ProviderUsage, UsageMode, UsageProviderId } from '../../api/usage';
import { DESKTOP_QUERY, useMediaQuery } from '../../workspace/useMediaQuery';
import { Popover } from '../ui/Popover';
import { UsageDetailCard } from './UsageDetailCard';
import { orderedProviders } from './usageModel';
import { UsagePopover, type UsagePopoverProps } from './UsagePopover';

const FLYOUT_WIDTH = 300;
const FLYOUT_GAP = 8;
const VIEWPORT_PAD = 8;
const DEFAULT_POPOVER_WIDTH = 420;

export interface UsageSurfaceAnchor {
  ref: RefObject<HTMLElement | null>;
  side?: 'up' | 'down';
  align?: 'start' | 'end';
  width?: number;
  maxHeight?: number;
}

export interface UsageSurfaceContentProps extends UsagePopoverProps {
  onModeChange: (mode: UsageMode) => void;
  /** Optional initial provider id for tests or pre-selected views. */
  initialSelectedId?: UsageProviderId | null;
}

export interface UsageSurfaceProps extends Omit<UsageSurfaceContentProps, 'onClose'> {
  open: boolean;
  anchor?: UsageSurfaceAnchor;
  onOpenChange: (open: boolean) => void;
  onClose?: () => void;
}

export interface FlyoutPosition {
  left: number;
  top: number;
  maxHeight: number;
}

/** Compute fixed position for the desktop detail flyout beside the popover rect. */
export function placeDetailFlyout(
  popoverRect: { left: number; right: number; top: number },
  viewport: { width: number; height: number },
  flyoutHeight = 200,
): FlyoutPosition {
  const rightLeft = popoverRect.right + FLYOUT_GAP;
  const left =
    rightLeft + FLYOUT_WIDTH <= viewport.width - VIEWPORT_PAD
      ? rightLeft
      : Math.max(VIEWPORT_PAD, popoverRect.left - FLYOUT_GAP - FLYOUT_WIDTH);
  const maxHeight = Math.max(0, viewport.height - VIEWPORT_PAD * 2);
  const clampedHeight = Math.min(Math.max(0, flyoutHeight), maxHeight);
  const top = Math.max(
    VIEWPORT_PAD,
    Math.min(popoverRect.top, viewport.height - VIEWPORT_PAD - clampedHeight),
  );
  return { left, top, maxHeight };
}

function DesktopDetailFlyout({
  anchorContentRef,
  provider,
  mode,
  nowMs,
  refreshing,
  onRefresh,
  onModeChange,
  onBack,
}: {
  anchorContentRef: RefObject<HTMLDivElement | null>;
  provider: ProviderUsage;
  mode: UsageMode;
  nowMs?: number;
  refreshing: boolean;
  onRefresh: (id: UsageProviderId) => void;
  onModeChange: (mode: UsageMode) => void;
  onBack: () => void;
}) {
  const flyoutRef = useRef<HTMLDivElement | null>(null);
  const [pos, setPos] = useState<FlyoutPosition | null>(null);

  const updatePos = useCallback(() => {
    const dialogEl = anchorContentRef.current?.closest('[role="dialog"]');
    if (!dialogEl) return;
    const rect = dialogEl.getBoundingClientRect();
    const measuredHeight = flyoutRef.current?.getBoundingClientRect().height ?? 200;
    setPos(
      placeDetailFlyout(
        rect,
        {
          width: window.innerWidth,
          height: window.innerHeight,
        },
        measuredHeight,
      ),
    );
  }, [anchorContentRef]);

  useLayoutEffect(() => {
    updatePos();
    window.addEventListener('resize', updatePos);
    window.addEventListener('scroll', updatePos, true);
    return () => {
      window.removeEventListener('resize', updatePos);
      window.removeEventListener('scroll', updatePos, true);
    };
  }, [updatePos, provider.id]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' && event.key !== 'ArrowLeft') return;
      event.preventDefault();
      event.stopPropagation();
      onBack();
    };
    document.addEventListener('keydown', onKeyDown, true);
    return () => document.removeEventListener('keydown', onKeyDown, true);
  }, [onBack]);

  const flyout = (
    <div
      ref={flyoutRef}
      data-popover-inside="true"
      className="fixed z-popover overflow-y-auto rounded-xl"
      style={
        pos
          ? { left: pos.left, top: pos.top, maxHeight: pos.maxHeight }
          : { visibility: 'hidden', left: 0, top: 0 }
      }
    >
      <UsageDetailCard
        provider={provider}
        mode={mode}
        nowMs={nowMs}
        refreshing={refreshing}
        onRefresh={onRefresh}
        onModeChange={onModeChange}
        onBack={onBack}
      />
    </div>
  );

  return typeof document !== 'undefined' ? createPortal(flyout, document.body) : flyout;
}

export function UsageSheetContent({
  overview,
  prefs,
  nowMs,
  refreshing = false,
  onRefreshAll,
  onRefresh,
  onOpenSettings,
  onOpenDetails,
  onOpenHistory,
  onModeChange,
  initialSelectedId = null,
  onClose,
}: UsageSurfaceContentProps) {
  const [selectedId, setSelectedId] = useState<UsageProviderId | null>(initialSelectedId);

  const providers = orderedProviders(overview, prefs);
  const selectedProvider =
    selectedId !== null ? (providers.find((p) => p.id === selectedId) ?? null) : null;

  const isProviderRefreshing = (id: UsageProviderId): boolean =>
    typeof refreshing === 'boolean' ? refreshing : refreshing.has(id);

  if (selectedProvider) {
    return (
      <>
        <div className="flex items-center justify-between border-b border-border/60 px-2 py-1">
          <button
            type="button"
            aria-label="Back to providers"
            onClick={() => setSelectedId(null)}
            className="inline-flex min-h-[44px] items-center gap-1.5 rounded-lg px-2.5 text-[13px] font-medium text-fg transition hover:bg-fg/10"
          >
            <ArrowLeft className="h-4 w-4 text-muted" aria-hidden />
            <span>All providers</span>
          </button>
          <button
            type="button"
            aria-label="Close"
            onClick={onClose}
            className="inline-flex min-h-[44px] min-w-[44px] items-center justify-center rounded-lg text-muted transition hover:bg-fg/10 hover:text-fg"
          >
            <X className="h-4 w-4" aria-hidden />
          </button>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto">
          <UsageDetailCard
            provider={selectedProvider}
            mode={prefs.mode}
            nowMs={nowMs}
            refreshing={isProviderRefreshing(selectedProvider.id)}
            variant="sheet"
            onRefresh={onRefresh}
            onModeChange={onModeChange}
            onBack={() => setSelectedId(null)}
          />
        </div>
      </>
    );
  }

  return (
    <div className="min-h-0 flex-1 overflow-y-auto">
      <UsagePopover
        overview={overview}
        prefs={prefs}
        nowMs={nowMs}
        refreshing={refreshing}
        variant="sheet"
        onRefreshAll={onRefreshAll}
        onRefresh={onRefresh}
        onOpenSettings={onOpenSettings}
        onOpenDetails={(id) => {
          setSelectedId(id);
          onOpenDetails(id);
        }}
        onOpenHistory={onOpenHistory}
        onClose={onClose}
      />
    </div>
  );
}

function UsageSurfaceOpen({
  anchor,
  onOpenChange,
  onClose,
  initialSelectedId = null,
  ...panelProps
}: Omit<UsageSurfaceProps, 'open'>) {
  const desktop = useMediaQuery(DESKTOP_QUERY);
  const fallbackAnchorRef = useRef<HTMLElement | null>(null);
  const popoverContentRef = useRef<HTMLDivElement | null>(null);
  const [selectedId, setSelectedId] = useState<UsageProviderId | null>(initialSelectedId);

  const providers = orderedProviders(panelProps.overview, panelProps.prefs);
  const selectedProvider =
    selectedId !== null ? (providers.find((p) => p.id === selectedId) ?? null) : null;

  const isProviderRefreshing = (id: UsageProviderId): boolean =>
    typeof panelProps.refreshing === 'boolean'
      ? panelProps.refreshing
      : Boolean(panelProps.refreshing?.has(id));

  const focusRow = (id: UsageProviderId | null) => {
    if (!id) return;
    const row = popoverContentRef.current?.querySelector<HTMLElement>(
      `[role="menuitem"][data-provider-id="${id}"]`,
    );
    row?.focus();
  };

  const handleClose = () => {
    onClose?.();
    onOpenChange(false);
  };

  const handleBack = () => {
    const id = selectedId;
    setSelectedId(null);
    focusRow(id);
  };

  return (
    <>
      <Popover
        anchorRef={anchor?.ref ?? fallbackAnchorRef}
        onClose={handleClose}
        side={anchor?.side ?? 'up'}
        align={anchor?.align ?? 'end'}
        width={anchor?.width ?? DEFAULT_POPOVER_WIDTH}
        maxHeight={anchor?.maxHeight ?? 520}
        label="Usage · all agents"
        sheetOnMobile
      >
        {desktop ? (
          <div ref={popoverContentRef}>
            <UsagePopover
              overview={panelProps.overview}
              prefs={panelProps.prefs}
              nowMs={panelProps.nowMs}
              refreshing={panelProps.refreshing}
              variant="embedded"
              onRefreshAll={panelProps.onRefreshAll}
              onRefresh={panelProps.onRefresh}
              onOpenSettings={panelProps.onOpenSettings}
              onOpenDetails={(id) => {
                setSelectedId(id);
                panelProps.onOpenDetails(id);
              }}
              onHoverProvider={setSelectedId}
              onOpenHistory={panelProps.onOpenHistory}
              onClose={handleClose}
            />
          </div>
        ) : (
          <UsageSheetContent
            {...panelProps}
            initialSelectedId={initialSelectedId}
            onClose={handleClose}
          />
        )}
      </Popover>

      {desktop && selectedProvider !== null && (
        <DesktopDetailFlyout
          anchorContentRef={popoverContentRef}
          provider={selectedProvider}
          mode={panelProps.prefs.mode}
          nowMs={panelProps.nowMs}
          refreshing={isProviderRefreshing(selectedProvider.id)}
          onRefresh={panelProps.onRefresh}
          onModeChange={panelProps.onModeChange}
          onBack={handleBack}
        />
      )}
    </>
  );
}

export function UsageSurface({ open, ...rest }: UsageSurfaceProps) {
  if (!open) return null;
  return <UsageSurfaceOpen {...rest} />;
}
