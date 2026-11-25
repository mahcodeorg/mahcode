import { clsx } from 'clsx';
import { Brain, ChevronRight } from 'lucide-react';
import { useState } from 'react';
import { CopyButton } from '../ui/CopyButton';

export function ThinkingBlock({ text, active }: { text: string; active: boolean }) {
  const [open, setOpen] = useState(false);
  const preview = text.trim().split('\n').filter(Boolean).slice(-1)[0] ?? '';
  return (
    <div className="group/thought my-1">
      <div className="flex items-center gap-1.5">
        <button
          type="button"
          onClick={() => setOpen((v) => !v)}
          aria-expanded={open}
          className="flex min-h-[36px] min-w-0 items-center gap-1.5 rounded-md py-1 pr-2 text-sm text-muted hover:text-fg"
        >
          <ChevronRight className={clsx('h-3.5 w-3.5 shrink-0 transition-transform', open && 'rotate-90')} />
          <Brain className={clsx('h-3.5 w-3.5 shrink-0', active && 'pulse-dot text-accent')} />
          <span className={clsx('shrink-0 font-medium', active && 'shimmer-text')}>
            {active ? 'Thinking' : 'Thought'}
          </span>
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
        <div className="ml-[7px] whitespace-pre-wrap border-l-2 border-border pl-4 text-sm leading-relaxed text-muted">{text.trim()}</div>
      )}
    </div>
  );
}
