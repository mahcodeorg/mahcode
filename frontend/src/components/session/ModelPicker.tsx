import { clsx } from 'clsx';
import { ChevronDown, Cpu } from 'lucide-react';
import { useCallback, useContext, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import type { ModelInfo } from '../../api/types';
import { cleanModelName, deduplicateModels, effortLabel, getAvailableEfforts, parseModelEffort, resolveModelForEffort } from '../../lib/models';
import { buildPickerRows, pickerKey, selectedRowIndex, type PickerAction, type PickerNav } from '../../lib/modelPickerNav';
import { baseModelId, buildProviderEntries, initialPanel, providerKey } from '../../lib/modelProviders';
import { groupModels } from '../../lib/modelTiers';
import { FavoriteModelsContext, type FavoriteModels } from '../../session/useFavoriteModels';
import { EngineIcon, externalEngine } from '../ui/EngineIcon';
import { Popover } from '../ui/Popover';
import { EffortSlider } from './EffortSlider';
import { ModelPickerView } from './ModelPickerView';

const PICKER_WIDTH = 820;
const PICKER_HEIGHT = 580;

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

/** Visible picker models: optionally native-only, deduplicated by reasoning effort. */
export function pickerModels(models: ModelInfo[], nativeOnly: boolean): { visible: ModelInfo[]; deduped: ModelInfo[] } {
  const visible = nativeOnly ? models.filter(isNativeModel) : models;
  return { visible, deduped: deduplicateModels(visible) };
}

const CLOSED_NAV: PickerNav = { pane: 'models', activeIndex: -1 };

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
  disabledModelReason,
  favorites: favoritesProp,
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
  /** Returns a short reason when a model should be disabled in the picker. */
  disabledModelReason?: (model: ModelInfo) => string | null;
  /** Favorites source; defaults to the workspace context. Stars are hidden when neither exists. */
  favorites?: FavoriteModels | null;
}) {
  const contextFavorites = useContext(FavoriteModelsContext);
  const favorites = favoritesProp === undefined ? contextFavorites : favoritesProp;
  const [innerOpen, setInnerOpen] = useState(false);
  const open = openProp ?? innerOpen;
  const setOpen = useCallback((next: boolean) => (onOpenChange ? onOpenChange(next) : setInnerOpen(next)), [onOpenChange]);
  const [query, setQuery] = useState('');
  const [panel, setPanel] = useState('');
  const [olderOpenFor, setOlderOpenFor] = useState<string | null>(null);
  const [nav, setNav] = useState<PickerNav>(CLOSED_NAV);
  const listboxId = useId();
  const triggerRef = useRef<HTMLButtonElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const prevQueryRef = useRef('');
  const chosenRef = useRef(false);

  const { visible, deduped } = useMemo(() => pickerModels(models, nativeOnly), [models, nativeOnly]);
  const favoriteIds = favorites?.ids ?? null;
  const favoriteSet = useMemo(() => (favoriteIds ? new Set(favoriteIds.map(baseModelId)) : null), [favoriteIds]);
  const entries = useMemo(() => buildProviderEntries(deduped, favoriteIds), [deduped, favoriteIds]);
  const searching = query.trim().length > 0;
  const rows = useMemo(
    () => buildPickerRows({ models: deduped, query, panel, favoriteIds, olderOpen: olderOpenFor === panel }),
    [deduped, query, panel, favoriteIds, olderOpenFor],
  );

  const close = useCallback(() => setOpen(false), [setOpen]);

  // Opening: land on the current model's provider with its row active; refresh favorites.
  const refreshFavorites = favorites?.refresh;
  useLayoutEffect(() => {
    if (!open) {
      setQuery('');
      setNav(CLOSED_NAV);
      prevQueryRef.current = '';
      return;
    }
    chosenRef.current = false;
    const start = initialPanel(value, deduped, entries);
    const current = value ? deduped.find((m) => baseModelId(m.id) === baseModelId(value)) : undefined;
    const olderFor = current?.secondary ? providerKey(current) : null;
    setPanel(start);
    setOlderOpenFor(olderFor);
    const startRows = buildPickerRows({ models: deduped, query: '', panel: start, favoriteIds, olderOpen: olderFor === start });
    setNav({ pane: 'models', activeIndex: selectedRowIndex(startRows, value) });
    refreshFavorites?.();
    inputRef.current?.focus({ preventScroll: true });
    const frame = requestAnimationFrame(() => inputRef.current?.focus({ preventScroll: true }));
    return () => cancelAnimationFrame(frame);
    // Only on open: later model/favorites updates must not yank the selection.
  }, [open]);

  // A changed query preselects the top match; clearing it returns to the panel's current row.
  useLayoutEffect(() => {
    if (!open || prevQueryRef.current === query) return;
    prevQueryRef.current = query;
    if (listRef.current) listRef.current.scrollTop = 0;
    setNav({ pane: 'models', activeIndex: query.trim() ? (rows.length > 0 ? 0 : -1) : selectedRowIndex(rows, value) });
  }, [open, query, rows, value]);

  useLayoutEffect(() => {
    if (nav.activeIndex >= rows.length) setNav((prev) => ({ ...prev, activeIndex: rows.length > 0 ? rows.length - 1 : -1 }));
  }, [nav.activeIndex, rows.length]);

  const activeDescendant =
    !searching && nav.pane === 'providers'
      ? `${listboxId}-prov-${panel}`
      : nav.activeIndex >= 0 && rows[nav.activeIndex]
        ? `${listboxId}-opt-${nav.activeIndex}`
        : undefined;

  useEffect(() => {
    if (!open || !activeDescendant) return;
    document.getElementById(activeDescendant)?.scrollIntoView?.({ block: 'nearest' });
  }, [open, activeDescendant]);

  const choose = (id: string) => {
    if (chosenRef.current) return;
    const candidate = visible.find((m) => m.id === id);
    if (candidate && disabledModelReason?.(candidate)) return;
    chosenRef.current = true;
    const available = getAvailableEfforts(id, visible);
    let resolved = id;
    if (available.length > 0) {
      const { effort } = parseModelEffort(value);
      const target = effort && available.includes(effort) ? effort : available.includes('high') ? 'high' : (available[0] ?? 'medium');
      resolved = resolveModelForEffort(id, target, visible);
    }
    onChange(resolved);
    close();
    triggerRef.current?.focus();
  };

  const selectPanel = (key: string, pane: PickerNav['pane']) => {
    setPanel(key);
    if (query) setQuery('');
    prevQueryRef.current = '';
    if (listRef.current) listRef.current.scrollTop = 0;
    setNav({ pane, activeIndex: -1 });
  };

  const runAction = (action: PickerAction) => {
    switch (action.type) {
      case 'choose':
        return choose(action.id);
      case 'toggleOlder':
        return setOlderOpenFor((prev) => (prev === panel ? null : panel));
      case 'panel':
        return selectPanel(action.key, 'providers');
      case 'clearQuery':
        return setQuery('');
      case 'close':
        close();
        triggerRef.current?.focus();
    }
  };

  const handleKey = (event: KeyboardEvent<HTMLElement>): boolean => {
    if (event.altKey || event.ctrlKey || event.metaKey) return false;
    const result = pickerKey(nav, event, { searching, rows, providers: entries.map((e) => e.key), panel });
    if (!result.handled) return false;
    event.preventDefault();
    event.stopPropagation();
    setNav(result.nav);
    if (result.action) runAction(result.action);
    return true;
  };

  // Focus normally stays in the search field; keys pressed elsewhere in the picker still navigate or type.
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.target === inputRef.current) return;
    if (handleKey(event)) return;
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

  const hasReasoning = (model: ModelInfo) => Boolean(model.reasoning) || getAvailableEfforts(model.id, visible).length > 0;
  // Effort of the selected model: shown in the trigger and adjusted with the slider in the picker footer.
  const efforts = getAvailableEfforts(value, visible);
  const parsedEffort = parseModelEffort(value).effort;
  // null = no effort in the model id: the provider's default applies.
  const currentEffort = parsedEffort && efforts.includes(parsedEffort) ? parsedEffort : null;
  const effortText = parsedEffort
    ? effortLabel(parsedEffort, value, visible)
    : efforts.length > 0
      ? 'Default'
      : null;
  const effortFooter =
    efforts.length > 1 ? (
      <div className="flex shrink-0 items-center gap-3 border-t border-border/60 px-3.5 py-2.5">
        <span className="shrink-0 text-[11px] font-semibold uppercase tracking-wide text-faint">Effort</span>
        <EffortSlider
          efforts={efforts}
          value={currentEffort}
          onChange={(effort) => {
            const next = resolveModelForEffort(value, effort, visible);
            if (next && next !== value) onChange(next);
          }}
          className="min-w-0 max-w-[360px] flex-1"
        />
      </div>
    ) : null;

  return (
    <div className={clsx('min-w-0', className)}>
      <button
        ref={triggerRef}
        type="button"
        disabled={disabled}
        onClick={() => setOpen(!open)}
        aria-haspopup="listbox"
        aria-expanded={open}
        className="flex min-h-[36px] max-w-full items-center gap-1.5 rounded-lg px-2 text-sm text-muted hover:bg-fg/[0.07] hover:text-fg disabled:cursor-not-allowed disabled:opacity-50"
        title={value ?? 'Default model'}
      >
        {externalEngine(value) ? (
          <EngineIcon engine={externalEngine(value)} className="h-3.5 w-3.5 shrink-0" />
        ) : (
          <Cpu className="h-3.5 w-3.5 shrink-0" />
        )}
        <span className="truncate">{shortModelName(value, models)}</span>
        {effortText && <span className="shrink-0 text-faint">· {effortText}</span>}
        <ChevronDown className="h-3.5 w-3.5 shrink-0" />
      </button>
      {open && (
        <Popover
          anchorRef={triggerRef}
          onClose={close}
          side={placement}
          align={placement === 'up' ? 'start' : 'end'}
          width={PICKER_WIDTH}
          maxHeight={PICKER_HEIGHT}
          label="Choose model"
         
        >
          <ModelPickerView
            listboxId={listboxId}
            inputRef={inputRef}
            listRef={listRef}
            query={query}
            onQueryChange={setQuery}
            onInputKeyDown={(event) => void handleKey(event)}
            onKeyDown={onKeyDown}
            activeDescendant={activeDescendant}
            entries={entries}
            panel={panel}
            pane={nav.pane}
            onSelectPanel={(key) => selectPanel(key, 'providers')}
            rows={rows}
            activeIndex={nav.activeIndex}
            onHoverRow={(activeIndex) => setNav({ pane: 'models', activeIndex })}
            value={value}
            favoriteIds={favoriteSet}
            onToggleFavorite={(id) => favorites?.toggle(id)}
            hasReasoning={hasReasoning}
            disabledModelReason={disabledModelReason}
            onChoose={choose}
            onToggleOlder={() => runAction({ type: 'toggleOlder' })}
            footer={effortFooter}
          />
        </Popover>
      )}
    </div>
  );
}
