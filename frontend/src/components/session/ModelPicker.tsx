import { clsx } from 'clsx';
import { ChevronDown, Cpu, Search } from 'lucide-react';
import { useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import type { ModelInfo } from '../../api/types';
import {
  cleanModelName,
  deduplicateModels,
  getAvailableEfforts,
  parseModelEffort,
  resolveModelForEffort,
} from '../../lib/models';
import { buildNavItems, groupModels, isSameBaseModel, navKey, placeFlyout, type FlyoutPlacement, type NavState } from '../../lib/modelTiers';
import { EngineIcon, externalEngine } from '../ui/EngineIcon';
import { Popover } from '../ui/Popover';
import { FlyoutSurface, ModelOptionRow, MoreModelsList, MoreModelsRow } from './ModelPickerMore';

const FLYOUT_WIDTH = 320;
const HOVER_OPEN_MS = 150;

export { groupModels };

export function shortModelName(id: string | null, models: ModelInfo[]): string {
  if (!id) return 'Default model';
  const model = models.find((m) => m.id === id);
  if (model && model.name !== model.id) return cleanModelName(model.name);
  const parsed = parseModelEffort(id);
  const base = parsed.baseId || id;
  const baseModel = models.find((m) => m.id === base || parseModelEffort(m.id).baseId === base);
  if (baseModel && baseModel.name !== baseModel.id) return cleanModelName(baseModel.name);
  return cleanModelName(base.split('/').slice(1).join('/') || base);
}

export function isNativeModel(model: Pick<ModelInfo, 'id'>): boolean {
  return !/^(antigravity|agy|claude-code|claude-cli|codex|codex-cli)\//i.test(model.id);
}

export function ModelPicker({
  models,
  value,
  onChange,
  placement = 'up',
  className,
  open: openProp,
  onOpenChange,
  nativeOnly = false,
  disabled = false,
}: {
  models: ModelInfo[];
  value: string | null;
  onChange: (id: string) => void;
  placement?: 'up' | 'down';
  className?: string;
  /** Controlled open state (e.g. opened by the `/model` command). */
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  /** Exclude external CLI engine models (used when picking a native summary model). */
  nativeOnly?: boolean;
  disabled?: boolean;
}) {
  const [innerOpen, setInnerOpen] = useState(false);
  const open = openProp ?? innerOpen;
  const setOpen = useCallback((next: boolean) => (onOpenChange ? onOpenChange(next) : setInnerOpen(next)), [onOpenChange]);
  const [query, setQuery] = useState('');
  const [nav, setNav] = useState<NavState>({ activeIndex: -1, open: null, flyoutIndex: -1 });
  const [flyout, setFlyout] = useState<FlyoutPlacement | null>(null);
  const activeIndex = nav.activeIndex;
  const setActiveIndex = useCallback((activeIndex: number) => setNav((prev) => ({ ...prev, activeIndex })), []);
  const listboxId = useId();
  const triggerRef = useRef<HTMLButtonElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const prevQueryRef = useRef('');
  const moreRowRefs = useRef(new Map<string, HTMLButtonElement>());
  const hoverTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  // Group models deduplicated by reasoning effort
  const visibleModels = useMemo(
    () => (nativeOnly ? models.filter(isNativeModel) : models),
    [models, nativeOnly],
  );
  const dedupedModels = useMemo(() => deduplicateModels(visibleModels), [visibleModels]);
  const groups = useMemo(() => groupModels(dedupedModels, query), [dedupedModels, query]);
  const inline = flyout?.mode === 'inline';
  const items = useMemo(() => buildNavItems(groups, query, inline ? nav.open : null), [groups, query, inline, nav.open]);
  const indexOfItem = useMemo(() => new Map(items.map((item, idx) => [item, idx])), [items]);
  const flyoutItem = !inline && nav.open ? items.find((i) => i.kind === 'more' && i.provider === nav.open) : undefined;
  const flyoutModels = flyoutItem?.kind === 'more' ? flyoutItem.models : [];

  const clearHover = () => {
    if (hoverTimer.current) clearTimeout(hoverTimer.current);
    hoverTimer.current = null;
  };

  const resetState = useCallback(() => {
    setQuery('');
    setNav({ activeIndex: -1, open: null, flyoutIndex: -1 });
    setFlyout(null);
    prevQueryRef.current = '';
  }, []);

  const close = useCallback(() => {
    setOpen(false);
    resetState();
  }, [setOpen, resetState]);

  useEffect(() => () => clearHover(), []);

  // Focus the search field immediately on open and scroll the selected option into view inside the list.
  useEffect(() => {
    if (!open) {
      resetState();
      return;
    }
    inputRef.current?.focus({ preventScroll: true });
    const frame = requestAnimationFrame(() => {
      inputRef.current?.focus({ preventScroll: true });
      if (prevQueryRef.current.trim()) return;
      const list = listRef.current;
      const selected = list?.querySelector<HTMLButtonElement>('[role="option"][aria-selected="true"]');
      if (list && selected) {
        const listRect = list.getBoundingClientRect();
        const itemRect = selected.getBoundingClientRect();
        if (itemRect.top < listRect.top) {
          list.scrollTop -= listRect.top - itemRect.top;
        } else if (itemRect.bottom > listRect.bottom) {
          list.scrollTop += itemRect.bottom - listRect.bottom;
        }
      }
    });
    return () => cancelAnimationFrame(frame);
  }, [open, resetState]);

  // Whenever the search query changes, scroll the list back to top, close any flyout and preselect the top match.
  useLayoutEffect(() => {
    if (!open) return;
    const fallback = query.trim().length > 0 && items.length > 0 ? 0 : -1;
    if (prevQueryRef.current !== query) {
      prevQueryRef.current = query;
      if (listRef.current) listRef.current.scrollTop = 0;
      setNav({ activeIndex: fallback, open: null, flyoutIndex: -1 });
      setFlyout(null);
      return;
    }
    if (activeIndex >= items.length) setActiveIndex(fallback);
  }, [open, query, items.length, activeIndex, setActiveIndex]);

  const scrollOptionIntoView = useCallback(
    (id: string, index: number) => {
      if (index < 0) return;
      if (index === 0 && id.includes('-opt-') && listRef.current) {
        listRef.current.scrollTop = 0;
        return;
      }
      document.getElementById(`${id}${index}`)?.scrollIntoView({ block: 'nearest' });
    },
    [],
  );

  const choose = (id: string) => {
    clearHover();
    const available = getAvailableEfforts(id, visibleModels);
    let resolved = id;
    if (available.length > 0) {
      const { effort } = parseModelEffort(value);
      if (effort && available.includes(effort)) {
        resolved = resolveModelForEffort(id, effort, visibleModels);
      } else {
        const fallback = available.includes('high') ? 'high' : (available[0] ?? 'medium');
        resolved = resolveModelForEffort(id, fallback, visibleModels);
      }
    }
    onChange(resolved);
    close();
    triggerRef.current?.focus();
  };

  /** Measures where the flyout for `provider` fits (right, left, or inline accordion). */
  const measureFlyout = (provider: string, count: number): FlyoutPlacement => {
    const row = moreRowRefs.current.get(provider);
    const panel = row?.closest('[role="dialog"]');
    if (!row || !panel) return { mode: 'inline' };
    return placeFlyout(
      panel.getBoundingClientRect(),
      row.getBoundingClientRect(),
      { width: window.innerWidth, height: window.innerHeight },
      { width: FLYOUT_WIDTH, height: Math.min(420, count * 44 + 40) },
    );
  };

  const openMore = (provider: string, count: number, keyboard: boolean) => {
    clearHover();
    const placed = measureFlyout(provider, count);
    setFlyout(placed);
    setNav({
      activeIndex: items.findIndex((i) => i.kind === 'more' && i.provider === provider),
      open: provider,
      flyoutIndex: keyboard && placed.mode !== 'inline' ? 0 : -1,
    });
  };

  const closeMore = () => {
    clearHover();
    setNav((prev) => ({ ...prev, open: null, flyoutIndex: -1 }));
    setFlyout(null);
  };

  const handleNavKey = (event: KeyboardEvent<HTMLElement>): boolean => {
    const result = navKey(nav, event.key, items, inline);
    if (!result.handled) return false;
    event.preventDefault();
    event.stopPropagation();
    if (result.choose) {
      choose(result.choose);
      return true;
    }
    const next = result.state;
    if (next.open && next.open !== nav.open) {
      const more = items.find((i) => i.kind === 'more' && i.provider === next.open);
      openMore(next.open, more?.kind === 'more' ? more.models.length : 0, true);
      return true;
    }
    if (!next.open && nav.open) setFlyout(null);
    setNav(next);
    if (next.open && !inline) requestAnimationFrame(() => scrollOptionIntoView(`${listboxId}-fly-`, next.flyoutIndex));
    else requestAnimationFrame(() => scrollOptionIntoView(`${listboxId}-opt-`, next.activeIndex));
    return true;
  };

  const onInputKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    // Left/Right move the caret in the search field unless they drive the More flyout.
    if ((event.key === 'ArrowLeft' || event.key === 'ArrowRight') && !nav.open && items[activeIndex]?.kind !== 'more') return;
    if (event.key === 'Enter' && activeIndex < 0 && !nav.open && query.trim() && items[0]?.kind === 'model') {
      event.preventDefault();
      event.stopPropagation();
      choose(items[0].model.id);
      return;
    }
    handleNavKey(event);
  };

  // Keep keyboard navigation anchored to the search input while allowing arrow/enter selection
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.target === inputRef.current || document.activeElement === inputRef.current) return;
    if (handleNavKey(event)) return;
    if (event.key === 'Backspace') {
      event.preventDefault();
      inputRef.current?.focus();
      setQuery((prev) => prev.slice(0, -1));
    } else if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
      event.preventDefault();
      inputRef.current?.focus();
      setQuery((prev) => prev + event.key);
    }
  };

  const isCurrentModelSelected = (modelId: string) => isSameBaseModel(value, modelId);
  const activeDescendant =
    nav.open && !inline && nav.flyoutIndex >= 0
      ? `${listboxId}-fly-${nav.flyoutIndex}`
      : activeIndex >= 0 && items[activeIndex]
        ? `${listboxId}-opt-${activeIndex}`
        : undefined;

  return (
    <div className={clsx('min-w-0', className)}>
      <button
        ref={triggerRef}
        type="button"
        disabled={disabled}
        onClick={() => (open ? close() : setOpen(true))}
        aria-haspopup="listbox"
        aria-expanded={open}
        className="flex min-h-[36px] max-w-full items-center gap-1.5 rounded-lg px-2 text-sm text-muted hover:bg-raised hover:text-fg disabled:cursor-not-allowed disabled:opacity-50"
        title={value ?? 'Default model'}
      >
        {externalEngine(value) ? (
          <EngineIcon engine={externalEngine(value)} className="h-3.5 w-3.5 shrink-0" />
        ) : (
          <Cpu className="h-3.5 w-3.5 shrink-0" />
        )}
        <span className="truncate">{shortModelName(value, models)}</span>
        <ChevronDown className="h-3.5 w-3.5 shrink-0" />
      </button>
      {open && (
        <Popover anchorRef={triggerRef} onClose={close} side={placement} align={placement === 'up' ? 'start' : 'end'} label="Choose model">
          <div className="flex min-h-0 flex-1 flex-col" onKeyDown={onKeyDown}>
            <div className="relative shrink-0 border-b border-border p-2">
              <Search className="pointer-events-none absolute left-5 top-1/2 h-4 w-4 -translate-y-1/2 text-faint" />
              <input
                ref={inputRef}
                autoFocus
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                onKeyDown={onInputKeyDown}
                placeholder="Search models"
                aria-label="Search models"
                role="combobox"
                aria-expanded={open}
                aria-autocomplete="list"
                aria-controls={listboxId}
                aria-activedescendant={activeDescendant}
                className="min-h-[40px] w-full rounded-lg bg-bg pl-9 pr-3 text-[16px] placeholder:text-faint focus:outline-none sm:text-sm"
              />
            </div>
            <div ref={listRef} id={listboxId} className="scroll-thin min-h-0 flex-1 overflow-y-auto p-1 overscroll-contain touch-pan-y" role="listbox" aria-label="Models">
              {groups.length === 0 && <p className="px-3 py-6 text-center text-sm text-muted">No models</p>}
              {groups.map(([provider]) => (
                <div key={provider} className="py-1" role="group" aria-label={provider}>
                  <div className="px-3 py-1 text-[11px] font-semibold uppercase tracking-wide text-faint">{provider}</div>
                  {items
                    .filter((item) => item.provider === provider)
                    .map((item) => {
                      const idx = indexOfItem.get(item) ?? -1;
                      const active = idx === activeIndex && !(nav.open && !inline && nav.flyoutIndex >= 0);
                      if (item.kind === 'more') {
                        const selectedInside = item.models.find((m) => isCurrentModelSelected(m.id));
                        return (
                          <MoreModelsRow
                            key={`more-${provider}`}
                            provider={provider}
                            count={item.models.length}
                            domId={`${listboxId}-opt-${idx}`}
                            active={active}
                            expanded={nav.open === provider}
                            inline={inline}
                            selectedLabel={selectedInside ? cleanModelName(selectedInside.name) : null}
                            rowRef={(el) => {
                              if (el) moreRowRefs.current.set(provider, el);
                              else moreRowRefs.current.delete(provider);
                            }}
                            onToggle={() => (nav.open === provider ? closeMore() : openMore(provider, item.models.length, false))}
                            onHoverOpen={() => {
                              clearHover();
                              if (nav.open === provider) return;
                              hoverTimer.current = setTimeout(() => openMore(provider, item.models.length, false), HOVER_OPEN_MS);
                            }}
                            onHoverCancel={clearHover}
                          />
                        );
                      }
                      return (
                        <ModelOptionRow
                          key={item.model.id}
                          model={item.model}
                          domId={`${listboxId}-opt-${idx}`}
                          active={active}
                          nested={item.nested}
                          selected={isCurrentModelSelected(item.model.id)}
                          onChoose={choose}
                          onHover={() => {
                            // Hovering a top-level row dismisses an open side flyout, like native menus.
                            if (nav.open && !inline) closeMore();
                            setActiveIndex(idx);
                          }}
                        />
                      );
                    })}
                </div>
              ))}
            </div>
          </div>
          {flyoutItem && flyout && flyout.mode !== 'inline' && (
            <FlyoutSurface left={flyout.left} top={flyout.top} width={FLYOUT_WIDTH} maxHeight={flyout.maxHeight}>
              <MoreModelsList
                provider={flyoutItem.provider}
                models={flyoutModels}
                activeIndex={nav.flyoutIndex}
                idPrefix={`${listboxId}-fly`}
                isSelected={isCurrentModelSelected}
                onChoose={choose}
                onHover={(flyoutIndex) => setNav((prev) => ({ ...prev, flyoutIndex }))}
              />
            </FlyoutSurface>
          )}
        </Popover>
      )}
    </div>
  );
}
