import { clsx } from 'clsx';
import { Check, ChevronDown, Cpu, Search } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import type { ModelInfo } from '../../api/types';
import { formatTokens } from '../../lib/format';
import {
  cleanModelName,
  deduplicateModels,
  getAvailableEfforts,
  parseModelEffort,
  resolveModelForEffort,
} from '../../lib/models';
import { EngineIcon, externalEngine } from '../ui/EngineIcon';
import { Popover } from '../ui/Popover';

export function groupModels(models: ModelInfo[], query: string): [string, ModelInfo[]][] {
  const term = query.trim().toLowerCase();
  const groups = new Map<string, ModelInfo[]>();
  for (const model of models) {
    if (term && !`${model.id} ${model.name} ${model.provider}`.toLowerCase().includes(term)) continue;
    const key = model.provider || 'other';
    groups.set(key, [...(groups.get(key) ?? []), model]);
  }
  return [...groups.entries()].sort(([a], [b]) => a.localeCompare(b));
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
  const triggerRef = useRef<HTMLButtonElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);

  // Group models deduplicated by reasoning effort
  const dedupedModels = useMemo(() => deduplicateModels(models), [models]);
  const groups = useMemo(() => groupModels(dedupedModels, query), [dedupedModels, query]);

  const close = useCallback(() => {
    setOpen(false);
    setQuery('');
  }, [setOpen]);

  // Focus the search field immediately on open and scroll the selected option into view inside the list.
  useEffect(() => {
    if (!open) {
      setQuery('');
      return;
    }
    inputRef.current?.focus({ preventScroll: true });
    const frame = requestAnimationFrame(() => {
      inputRef.current?.focus({ preventScroll: true });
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
      const first = listRef.current?.querySelector<HTMLButtonElement>('[role="option"]');
      if (first) {
        first.click();
      }
    } else if (event.key === 'ArrowDown') {
      event.preventDefault();
      event.stopPropagation();
      const first = listRef.current?.querySelector<HTMLButtonElement>('[role="option"]');
      if (first) {
        first.focus();
        first.scrollIntoView({ block: 'nearest' });
      }
    }
  };

  // Arrow keys move between options; typing printable keys routes back to the search input
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      if (event.target === inputRef.current || document.activeElement === inputRef.current) return;
      const options = [...(listRef.current?.querySelectorAll<HTMLButtonElement>('[role="option"]') ?? [])];
      if (options.length === 0) return;
      event.preventDefault();
      const index = options.indexOf(document.activeElement as HTMLButtonElement);
      if (event.key === 'ArrowUp' && index === 0) {
        inputRef.current?.focus();
        return;
      }
      const next =
        event.key === 'ArrowDown'
          ? (index + 1) % options.length
          : index <= 0
            ? options.length - 1
            : index - 1;
      options[next]?.focus();
      options[next]?.scrollIntoView({ block: 'nearest' });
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
                className="min-h-[40px] w-full rounded-lg bg-bg pl-9 pr-3 text-[16px] placeholder:text-faint focus:outline-none sm:text-sm"
              />
            </div>
            <div ref={listRef} className="scroll-thin min-h-0 flex-1 overflow-y-auto p-1 overscroll-contain touch-pan-y" role="listbox" aria-label="Models">
              {groups.length === 0 && <p className="px-3 py-6 text-center text-sm text-muted">No models</p>}
              {groups.map(([provider, list]) => (
                <div key={provider} className="py-1" role="group" aria-label={provider}>
                  <div className="px-3 py-1 text-[11px] font-semibold uppercase tracking-wide text-faint">{provider}</div>
                  {list.map((model) => (
                    <button
                      key={model.id}
                      type="button"
                      role="option"
                      aria-selected={isCurrentModelSelected(model.id)}
                      onMouseDown={(e) => e.preventDefault()}
                      onClick={() => choose(model.id)}
                      className="flex min-h-[44px] w-full items-center gap-2 rounded-lg px-3 py-1.5 text-left hover:bg-raised focus:bg-raised focus:outline-none"
                    >
                      <EngineIcon engine={externalEngine(model.provider)} className="h-4 w-4 shrink-0" />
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
                  ))}
                </div>
              ))}
            </div>
          </div>
        </Popover>
      )}
    </div>
  );
}
