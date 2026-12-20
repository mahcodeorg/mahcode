import { clsx } from 'clsx';
import { Brain, ChevronRight } from 'lucide-react';
import { useState } from 'react';
import { formatDuration } from '../../session/turns';
import { CopyButton } from '../ui/CopyButton';

export function ThinkingBlock({
  text,
  active,
  durationMs,
}: {
  text: string;
  active: boolean;
  durationMs?: number | null;
}) {
  const [open, setOpen] = useState(false);
  const preview = text.trim().split('\n').filter(Boolean).slice(-1)[0] ?? '';
  const label = active
    ? 'Thinking'
    : durationMs !== null && durationMs !== undefined && durationMs > 0
      ? `Thought for ${formatDuration(durationMs)}`
      : 'Thought';

  return (
    <div className="group/thought my-1">
      <div className="flex items-center gap-1.5">
        <button
          type="button"
          onClick={() => setOpen((v) => !v)}
          aria-expanded={open}
          className="flex min-h-[36px] min-w-0 items-center gap-1.5 rounded-md py-1 pr-2 text-xs text-muted hover:text-fg"
        >
          <Brain className={clsx('h-3.5 w-3.5 shrink-0', active && 'pulse-dot text-accent')} />
          <span className={clsx('shrink-0 font-medium', active && 'shimmer-text')}>
            {label}
          </span>
          <ChevronRight className={clsx('h-3.5 w-3.5 shrink-0 transition-transform', open && 'rotate-90')} />
          {!open && active && <span className="truncate text-faint">{preview}</span>}
        </button>
        {open && (
          <CopyButton
            text={text.trim()}
            label="Copy thinking"
            className="can-hover:opacity-0 can-hover:group-hover/thought:opacity-100 can-hover:group-focus-within/thought:opacity-100 can-hover:focus-visible:opacity-100"
          />
        )}
      </div>
      {open && (
        <div className="ml-[7px] whitespace-pre-wrap border-l-2 border-border pl-4 text-xs leading-relaxed text-muted">{text.trim()}</div>
      )}
    </div>
  );
}
