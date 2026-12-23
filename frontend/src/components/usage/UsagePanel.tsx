import { useRef, useState } from 'react';
import type { UsageMode, UsageProviderId } from '../../api/usage';
import { UsageDetailCard } from './UsageDetailCard';
import { orderedProviders } from './usageModel';
import { UsagePopover, type UsagePopoverProps } from './UsagePopover';

export interface UsagePanelProps extends UsagePopoverProps {
  onModeChange: (mode: UsageMode) => void;
  /** Optional initial provider id for tests or pre-selected views. */
  initialSelectedId?: UsageProviderId | null;
}

export function UsagePanel({
  overview,
  prefs,
  nowMs,
  refreshing = false,
  onRefreshAll,
  onRefresh,
  onOpenSettings,
  onOpenDetails,
  onOpenHistory,
  onClose,
  onModeChange,
  initialSelectedId = null,
}: UsagePanelProps) {
  const [selectedId, setSelectedId] = useState<UsageProviderId | null>(initialSelectedId);
  const panelRef = useRef<HTMLDivElement | null>(null);

  const providers = orderedProviders(overview, prefs);
  const selectedProvider =
    selectedId !== null ? providers.find((p) => p.id === selectedId) ?? null : null;

  const isProviderRefreshing = (id: UsageProviderId): boolean =>
    typeof refreshing === 'boolean' ? refreshing : refreshing.has(id);

  const focusRow = (id: UsageProviderId | null) => {
    if (!id) return;
    const row = panelRef.current?.querySelector<HTMLElement>(
      `[role="menuitem"][data-provider-id="${id}"]`,
    );
    row?.focus();
  };

  const handleOpenDetails = (id: UsageProviderId) => {
    setSelectedId(id);
    onOpenDetails(id);
  };

  const handleBack = () => {
    const id = selectedId;
    setSelectedId(null);
    focusRow(id);
  };

  const handlePopoverClose = () => {
    if (selectedId !== null) {
      handleBack();
      return;
    }
    onClose();
  };

  return (
    <div ref={panelRef} className="flex items-start gap-2">
      <UsagePopover
        overview={overview}
        prefs={prefs}
        nowMs={nowMs}
        refreshing={refreshing}
        onRefreshAll={onRefreshAll}
        onRefresh={onRefresh}
        onOpenSettings={onOpenSettings}
        onOpenDetails={handleOpenDetails}
        onHoverProvider={setSelectedId}
        onOpenHistory={onOpenHistory}
        onClose={handlePopoverClose}
      />
      {selectedProvider && (
        <UsageDetailCard
          provider={selectedProvider}
          mode={prefs.mode}
          nowMs={nowMs}
          refreshing={isProviderRefreshing(selectedProvider.id)}
          onRefresh={onRefresh}
          onModeChange={onModeChange}
          onBack={handleBack}
        />
      )}
    </div>
  );
}
