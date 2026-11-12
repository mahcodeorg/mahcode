import { clsx } from 'clsx';
import { Check, ChevronDown, Cpu, Search } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import type { ModelInfo } from '../../api/types';
import { formatTokens } from '../../lib/format';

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
  if (model && model.name !== model.id) return model.name;
  return id.split('/').slice(1).join('/') || id;
}

export function ModelPicker({
  models,
  value,
  onChange,
  placement = 'up',
  className,
}: {
  models: ModelInfo[];
  value: string | null;
  onChange: (id: string) => void;
  placement?: 'up' | 'down';
  className?: string;
}) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const rootRef = useRef<HTMLDivElement>(null);
  const groups = useMemo(() => groupModels(models, query), [models, query]);

  useEffect(() => {
    if (!open) return;
    const onDown = (event: PointerEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) setOpen(false);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') setOpen(false);
    };
    document.addEventListener('pointerdown', onDown);
    document.addEventListener('keydown', onKey);
    return () => {
      document.removeEventListener('pointerdown', onDown);
      document.removeEventListener('keydown', onKey);
    };
  }, [open]);

  const choose = (id: string) => {
    onChange(id);
    setOpen(false);
    setQuery('');
  };

  return (
    <div ref={rootRef} className={clsx('relative min-w-0', className)}>
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-haspopup="listbox"
        aria-expanded={open}
        className="flex min-h-[36px] max-w-full items-center gap-1.5 rounded-lg px-2 text-sm text-muted hover:bg-raised hover:text-fg"
        title={value ?? 'Default model'}
      >
        <Cpu className="h-3.5 w-3.5 shrink-0" />
        <span className="truncate">{shortModelName(value, models)}</span>
        <ChevronDown className="h-3.5 w-3.5 shrink-0" />
      </button>
      {open && (
        <>
          <div className="fixed inset-0 z-40 bg-black/30 sm:hidden" aria-hidden />
          <div
            className={clsx(
              'pb-safe fixed inset-x-0 bottom-0 z-50 flex max-h-[70dvh] flex-col rounded-t-2xl border border-border bg-surface shadow-xl',
              'sm:absolute sm:inset-x-auto sm:bottom-auto sm:max-h-[420px] sm:w-80 sm:rounded-xl sm:pb-0',
              placement === 'up' ? 'sm:bottom-full sm:left-0 sm:mb-2' : 'sm:right-0 sm:top-full sm:mt-2',
            )}
          >
            <div className="relative border-b border-border p-2">
              <Search className="pointer-events-none absolute left-5 top-1/2 h-4 w-4 -translate-y-1/2 text-faint" />
              <input
                autoFocus
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Search models"
                className="min-h-[40px] w-full rounded-lg bg-bg pl-9 pr-3 text-[16px] placeholder:text-faint focus:outline-none sm:text-sm"
              />
            </div>
            <div className="scroll-thin flex-1 overflow-y-auto p-1" role="listbox">
              {groups.length === 0 && <p className="px-3 py-6 text-center text-sm text-muted">No models</p>}
              {groups.map(([provider, list]) => (
                <div key={provider} className="py-1">
                  <div className="px-3 py-1 text-[11px] font-semibold uppercase tracking-wide text-faint">{provider}</div>
                  {list.map((model) => (
                    <button
                      key={model.id}
                      type="button"
                      role="option"
                      aria-selected={model.id === value}
                      onClick={() => choose(model.id)}
                      className="flex min-h-[44px] w-full items-center gap-2 rounded-lg px-3 py-1.5 text-left hover:bg-raised"
                    >
                      <span className="min-w-0 flex-1">
                        <span className="block truncate text-sm">{model.name}</span>
                        <span className="block truncate font-mono text-[11px] text-faint">
                          {model.id}
                          {model.contextWindowTokens ? ` · ${formatTokens(model.contextWindowTokens)} ctx` : ''}
                          {model.isActive ? ' · default' : ''}
                        </span>
                      </span>
                      {model.id === value && <Check className="h-4 w-4 shrink-0 text-accent" />}
                    </button>
                  ))}
                </div>
              ))}
            </div>
          </div>
        </>
      )}
    </div>
  );
}
