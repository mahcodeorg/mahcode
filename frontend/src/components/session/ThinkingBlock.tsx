import { clsx } from 'clsx';
import { Brain, ChevronRight } from 'lucide-react';
import { useState } from 'react';

export function ThinkingBlock({ text, active }: { text: string; active: boolean }) {
  const [open, setOpen] = useState(false);
  const preview = text.trim().split('\n').filter(Boolean).slice(-1)[0] ?? '';
  return (
    <div className="my-1">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
        className="flex min-h-[36px] max-w-full items-center gap-1.5 rounded-md py-1 pr-2 text-sm text-muted hover:text-fg"
      >
        <ChevronRight className={clsx('h-3.5 w-3.5 shrink-0 transition-transform', open && 'rotate-90')} />
        <Brain className={clsx('h-3.5 w-3.5 shrink-0', active && 'pulse-dot text-accent')} />
        <span className="shrink-0 font-medium">{active ? 'Thinking' : 'Thought'}</span>
        {!open && active && <span className="truncate text-faint">{preview}</span>}
      </button>
      {open && (
        <div className="ml-[7px] whitespace-pre-wrap border-l-2 border-border pl-4 text-sm leading-relaxed text-muted">{text.trim()}</div>
      )}
    </div>
  );
}
