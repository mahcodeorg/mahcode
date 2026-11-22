import { clsx } from 'clsx';
import { Brain, Check, ChevronDown, Flame, Sparkles, Zap } from 'lucide-react';
import { useCallback, useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import type { ModelInfo } from '../../api/types';
import {
  effortLabel,
  getAvailableEfforts,
  parseModelEffort,
  resolveModelForEffort,
  type ReasoningEffort,
} from '../../lib/models';
import { Popover } from '../ui/Popover';

function effortIcon(effort: ReasoningEffort): ReactNode {
  switch (effort) {
    case 'low':
      return <Zap className="h-3.5 w-3.5 shrink-0 text-faint" />;
    case 'medium':
      return <Brain className="h-3.5 w-3.5 shrink-0 text-accent" />;
    case 'high':
      return <Sparkles className="h-3.5 w-3.5 shrink-0 text-accent" />;
    case 'xhigh':
      return <Flame className="h-3.5 w-3.5 shrink-0 text-danger" />;
  }
}

const EFFORT_TITLES: Record<ReasoningEffort, { desc: string }> = {
  low: { desc: 'Fastest responses, lowest thinking budget' },
  medium: { desc: 'Balanced speed and depth' },
  high: { desc: 'Thorough reasoning and deep analysis' },
  xhigh: { desc: 'Maximum reasoning depth' },
};

export function ReasoningPicker({
  models,
  value,
  onChange,
  className,
  placement = 'up',
}: {
  models: ModelInfo[];
  value: string | null;
  onChange: (id: string) => void;
  className?: string;
  placement?: 'up' | 'down';
}) {
  const [open, setOpen] = useState(false);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const choseRef = useRef(false);

  const availableEfforts = getAvailableEfforts(value, models);
  const { effort: currentEffort } = parseModelEffort(value);

  const close = useCallback(() => {
    choseRef.current = false;
    setOpen(false);
  }, []);

  const effectiveEffort: ReasoningEffort = currentEffort ?? availableEfforts[0] ?? 'medium';

  // Auto-focus selected effort option when opened
  useEffect(() => {
    if (open) {
      choseRef.current = false;
      requestAnimationFrame(() => {
        const selected = listRef.current?.querySelector<HTMLButtonElement>('[role="option"][aria-selected="true"]');
        const first = listRef.current?.querySelector<HTMLButtonElement>('[role="option"]');
        const target = selected ?? first;
        if (target) {
          target.focus();
          target.scrollIntoView({ block: 'nearest' });
        }
      });
    }
  }, [open]);

  if (availableEfforts.length <= 0) {
    return null;
  }

  const choose = (effort: ReasoningEffort) => {
    const nextModelId = resolveModelForEffort(value, effort, models);
    if (nextModelId && nextModelId !== value) {
      onChange(nextModelId);
    }
    close();
    triggerRef.current?.focus();
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
    const options = [...(listRef.current?.querySelectorAll<HTMLButtonElement>('[role="option"]') ?? [])];
    if (options.length === 0) return;
    event.preventDefault();
    const index = options.indexOf(document.activeElement as HTMLButtonElement);
    const next =
      event.key === 'ArrowDown'
        ? (index + 1) % options.length
        : index <= 0
          ? options.length - 1
          : index - 1;
    options[next]?.focus();
    options[next]?.scrollIntoView({ block: 'nearest' });
  };

  return (
    <div className={clsx('shrink-0', className)}>
      <button
        ref={triggerRef}
        type="button"
        onClick={() => setOpen((prev) => !prev)}
        aria-haspopup="listbox"
        aria-expanded={open}
        className="flex min-h-[36px] max-w-full shrink-0 items-center gap-1 whitespace-nowrap rounded-lg border border-border/40 bg-surface/60 px-2 py-1 text-xs font-medium text-muted hover:border-border hover:bg-raised hover:text-fg"
        title={`Reasoning effort: ${effortLabel(effectiveEffort, value, models)}`}
        aria-label={`Reasoning effort: ${effortLabel(effectiveEffort, value, models)}`}
      >
        {effortIcon(effectiveEffort)}
        <span className="whitespace-nowrap">{effortLabel(effectiveEffort, value, models)}</span>
        <ChevronDown className="h-3 w-3 shrink-0 opacity-70" />
      </button>

      {open && (
        <Popover
          anchorRef={triggerRef}
          onClose={close}
          side={placement}
          align="start"
          width={240}
          label="Choose reasoning effort"
        >
          <div ref={listRef} className="p-1" role="listbox" aria-label="Reasoning effort" onKeyDown={onKeyDown}>
            <div className="px-3 py-1.5 text-[11px] font-semibold uppercase tracking-wide text-faint">
              Reasoning Effort
            </div>
            {availableEfforts.map((effort) => (
              <button
                key={effort}
                type="button"
                role="option"
                aria-selected={effort === effectiveEffort}
                onPointerDown={(e) => {
                  if (e.pointerType === 'mouse' && e.button === 0) {
                    e.preventDefault();
                    choseRef.current = true;
                    choose(effort);
                  }
                }}
                onMouseDown={(e) => e.preventDefault()}
                onClick={() => {
                  if (choseRef.current) {
                    choseRef.current = false;
                    return;
                  }
                  choose(effort);
                }}
                className="flex min-h-[38px] w-full items-center gap-2.5 rounded-lg px-3 py-1.5 text-left hover:bg-raised focus:bg-raised focus:outline-none"
              >
                {effortIcon(effort)}
                <span className="min-w-0 flex-1">
                  <span className="block text-xs font-medium">{effortLabel(effort, value, models)}</span>
                  <span className="block truncate text-[11px] text-faint">{EFFORT_TITLES[effort]?.desc}</span>
                </span>
                {effort === effectiveEffort && <Check className="h-3.5 w-3.5 shrink-0 text-accent" />}
              </button>
            ))}
          </div>
        </Popover>
      )}
    </div>
  );
}
