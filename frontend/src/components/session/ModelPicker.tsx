import { clsx } from 'clsx';
import { Check, ChevronDown, Cpu, Search } from 'lucide-react';
import { useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import type { ModelInfo } from '../../api/types';
import { formatTokens } from '../../lib/format';
import {
  cleanModelName,
  deduplicateModels,
  getAvailableEfforts,
  parseModelEffort,
  resolveModelForEffort,
  scoreModelMatch,
} from '../../lib/models';
import { EngineIcon, externalEngine } from '../ui/EngineIcon';
import { Popover } from '../ui/Popover';

export function groupModels(models: ModelInfo[], query: string): [string, ModelInfo[]][] {
  const trimmed = query.trim();
  if (!trimmed) {
    const groups = new Map<string, ModelInfo[]>();
    for (const model of models) {
      const key = model.provider || 'other';
      const list = groups.get(key);
      if (list) list.push(model);
      else groups.set(key, [model]);
    }
    return [...groups.entries()].sort(([a], [b]) => a.localeCompare(b));
  }

  const scored = new Map<string, { model: ModelInfo; score: number }[]>();
  for (const model of models) {
    const score = scoreModelMatch(model, trimmed);
    if (score <= 0) continue;
    const key = model.provider || 'other';
    const list = scored.get(key);
    if (list) list.push({ model, score });
    else scored.set(key, [{ model, score }]);
  }

  return [...scored.entries()]
    .map(([provider, items]) => {
      items.sort((a, b) => b.score - a.score || a.model.name.localeCompare(b.model.name));
      return { provider, top: items[0]?.score ?? 0, models: items.map((i) => i.model) };
    })
    .sort((a, b) => b.top - a.top || a.provider.localeCompare(b.provider))
    .map(({ provider, models: list }) => [provider, list]);
}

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

export function ModelPicker({
  models,
  value,
  onChange,
  placement = 'up',
  className,
  open: openProp,
  onOpenChange,
}: {
  models: ModelInfo[];
  value: string | null;
  onChange: (id: string) => void;
  placement?: 'up' | 'down';
  className?: string;
  /** Controlled open state (e.g. opened by the `/model` command). */
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
}) {
  const [innerOpen, setInnerOpen] = useState(false);
  const open = openProp ?? innerOpen;
  const setOpen = useCallback((next: boolean) => (onOpenChange ? onOpenChange(next) : setInnerOpen(next)), [onOpenChange]);
  const [query, setQuery] = useState('');
  const [activeIndex, setActiveIndex] = useState(-1);
  const listboxId = useId();
  const triggerRef = useRef<HTMLButtonElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const prevQueryRef = useRef('');
  const choseRef = useRef(false);

  // Group models deduplicated by reasoning effort
  const dedupedModels = useMemo(() => deduplicateModels(models), [models]);
  const groups = useMemo(() => groupModels(dedupedModels, query), [dedupedModels, query]);
  const flatModels = useMemo(() => groups.flatMap(([, list]) => list), [groups]);
  const optionIndexById = useMemo(() => {
    const map = new Map<string, number>();
    flatModels.forEach((m, idx) => map.set(m.id, idx));
    return map;
  }, [flatModels]);

  const close = useCallback(() => {
    choseRef.current = false;
    setOpen(false);
    setQuery('');
    setActiveIndex(-1);
    prevQueryRef.current = '';
  }, [setOpen]);

  // Focus the search field immediately on open and scroll the selected option into view inside the list.
  useEffect(() => {
    if (!open) {
      choseRef.current = false;
      setQuery('');
      setActiveIndex(-1);
      prevQueryRef.current = '';
      return;
    }
    choseRef.current = false;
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
  }, [open]);

  // Whenever the search query changes, scroll the list back to top and preselect the top match.
  useLayoutEffect(() => {
    if (!open) return;
    if (prevQueryRef.current !== query) {
      prevQueryRef.current = query;
      if (listRef.current) {
        listRef.current.scrollTop = 0;
      }
      setActiveIndex(query.trim().length > 0 && flatModels.length > 0 ? 0 : -1);
      return;
    }
    if (activeIndex >= flatModels.length) {
      setActiveIndex(query.trim().length > 0 && flatModels.length > 0 ? 0 : -1);
    }
  }, [open, query, flatModels.length, activeIndex]);

  const scrollOptionIntoView = useCallback(
    (index: number) => {
      if (index < 0 || !listRef.current) return;
      if (index === 0) {
        listRef.current.scrollTop = 0;
        return;
      }
      const el = document.getElementById(`${listboxId}-opt-${index}`);
      el?.scrollIntoView({ block: 'nearest' });
    },
    [listboxId],
  );

  const choose = (id: string) => {
    const available = getAvailableEfforts(id, models);
    let resolved = id;
    if (available.length > 0) {
      const { effort } = parseModelEffort(value);
      if (effort && available.includes(effort)) {
        resolved = resolveModelForEffort(id, effort, models);
      } else {
        const fallback = available.includes('high') ? 'high' : (available[0] ?? 'medium');
        resolved = resolveModelForEffort(id, fallback, models);
      }
    }
    onChange(resolved);
    close();
    triggerRef.current?.focus();
  };

  const onInputKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'Enter') {
      event.preventDefault();
      event.stopPropagation();
      const targetIndex = activeIndex >= 0 && activeIndex < flatModels.length ? activeIndex : query.trim().length > 0 ? 0 : -1;
      const picked = targetIndex >= 0 ? flatModels[targetIndex] : undefined;
      if (picked) {
        choose(picked.id);
      }
    } else if (event.key === 'ArrowDown') {
      event.preventDefault();
      event.stopPropagation();
      if (flatModels.length === 0) return;
      const next = activeIndex < 0 ? 0 : (activeIndex + 1) % flatModels.length;
      setActiveIndex(next);
      requestAnimationFrame(() => scrollOptionIntoView(next));
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      event.stopPropagation();
      if (flatModels.length === 0) return;
      const next = activeIndex <= 0 ? flatModels.length - 1 : activeIndex - 1;
      setActiveIndex(next);
      requestAnimationFrame(() => scrollOptionIntoView(next));
    }
  };

  // Keep keyboard navigation anchored to the search input while allowing arrow/enter selection
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      if (event.target === inputRef.current || document.activeElement === inputRef.current) return;
      if (flatModels.length === 0) return;
      event.preventDefault();
      const next =
        event.key === 'ArrowDown'
          ? activeIndex < 0
            ? 0
            : (activeIndex + 1) % flatModels.length
          : activeIndex <= 0
            ? flatModels.length - 1
            : activeIndex - 1;
      setActiveIndex(next);
      requestAnimationFrame(() => scrollOptionIntoView(next));
    } else if (document.activeElement !== inputRef.current && event.key === 'Backspace') {
      event.preventDefault();
      inputRef.current?.focus();
      setQuery((prev) => prev.slice(0, -1));
    } else if (
      document.activeElement !== inputRef.current &&
      event.key.length === 1 &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.altKey
    ) {
      event.preventDefault();
      inputRef.current?.focus();
      setQuery((prev) => prev + event.key);
    }
  };

  const isCurrentModelSelected = (modelId: string) => {
    if (!value) return false;
    if (modelId === value) return true;
    const currentBase = parseModelEffort(value).baseId;
    const targetBase = parseModelEffort(modelId).baseId;
    return Boolean(currentBase && targetBase && currentBase === targetBase);
  };

  return (
    <div className={clsx('min-w-0', className)}>
      <button
        ref={triggerRef}
        type="button"
        onClick={() => (open ? close() : setOpen(true))}
        aria-haspopup="listbox"
        aria-expanded={open}
        className="flex min-h-[36px] max-w-full items-center gap-1.5 rounded-lg px-2 text-sm text-muted hover:bg-raised hover:text-fg"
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
                aria-activedescendant={activeIndex >= 0 && flatModels[activeIndex] ? `${listboxId}-opt-${activeIndex}` : undefined}
                className="min-h-[40px] w-full rounded-lg bg-bg pl-9 pr-3 text-[16px] placeholder:text-faint focus:outline-none sm:text-sm"
              />
            </div>
            <div ref={listRef} id={listboxId} className="scroll-thin min-h-0 flex-1 overflow-y-auto p-1 overscroll-contain touch-pan-y" role="listbox" aria-label="Models">
              {groups.length === 0 && <p className="px-3 py-6 text-center text-sm text-muted">No models</p>}
              {groups.map(([provider, list]) => (
                <div key={provider} className="py-1" role="group" aria-label={provider}>
                  <div className="px-3 py-1 text-[11px] font-semibold uppercase tracking-wide text-faint">{provider}</div>
                  {list.map((model) => {
                    const idx = optionIndexById.get(model.id) ?? -1;
                    const active = idx >= 0 && idx === activeIndex;
                    return (
                      <button
                        key={model.id}
                        id={idx >= 0 ? `${listboxId}-opt-${idx}` : undefined}
                        type="button"
                        role="option"
                        aria-selected={isCurrentModelSelected(model.id)}
                        data-active={active ? 'true' : undefined}
                        onPointerDown={(e) => {
                          // WKWebView can drop click on first click when input has focus; select immediately for primary mouse button only.
                          if (e.pointerType === 'mouse' && e.button === 0) {
                            e.preventDefault();
                            choseRef.current = true;
                            choose(model.id);
                          }
                        }}
                        onMouseDown={(e) => e.preventDefault()}
                        onPointerMove={(e) => {
                          if (e.pointerType === 'mouse' && idx >= 0 && idx !== activeIndex) {
                            setActiveIndex(idx);
                          }
                        }}
                        onClick={() => {
                          if (choseRef.current) {
                            choseRef.current = false;
                            return;
                          }
                          choose(model.id);
                        }}
                        className={clsx(
                          'flex min-h-[44px] w-full items-center gap-2 rounded-lg px-3 py-1.5 text-left focus:outline-none',
                          active ? 'bg-accent/10' : 'hover:bg-raised focus:bg-raised',
                        )}
                      >
                        <EngineIcon engine={externalEngine(model.provider, model.id)} className="h-4 w-4 shrink-0" />
                        <span className="min-w-0 flex-1">
                          <span className="block truncate text-sm">{model.name}</span>
                          <span className="block truncate font-mono text-[11px] text-faint">
                            {model.id}
                            {model.contextWindowTokens ? ` · ${formatTokens(model.contextWindowTokens)} ctx` : ''}
                            {model.isActive ? ' · default' : ''}
                          </span>
                        </span>
                        {isCurrentModelSelected(model.id) && <Check className="h-4 w-4 shrink-0 text-accent" />}
                      </button>
                    );
                  })}
                </div>
              ))}
            </div>
          </div>
        </Popover>
      )}
    </div>
  );
}
