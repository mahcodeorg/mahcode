import type { ReactNode } from 'react';

export interface StatusBarItem {
  id: string;
  label: string;
  value?: string;
  tone?: 'neutral' | 'ok' | 'warn' | 'danger';
}

export interface StatusBarProps {
  left?: ReactNode;
  right?: ReactNode;
  items?: readonly StatusBarItem[];
}

const TONE_CLASSES: Record<NonNullable<StatusBarItem['tone']>, string> = {
  neutral: 'text-neutral-500 dark:text-neutral-400',
  ok: 'text-emerald-700 dark:text-emerald-300',
  warn: 'text-amber-700 dark:text-yellow-400',
  danger: 'text-red-600 dark:text-red-400',
};

/** Bottom status bar for workspace shell (host status, quotas, branch) (§5.6). */
export function StatusBar({ left, right, items = [] }: StatusBarProps) {
  return (
    <footer className="flex h-6 shrink-0 items-center justify-between gap-3 border-t border-neutral-200 bg-neutral-100 px-3 text-[11px] text-neutral-500 dark:border-white/[0.07] dark:bg-[#2a2a2a] dark:text-neutral-400">
      <div className="flex min-w-0 items-center gap-3">
        {left}
        {items.map((item) => (
          <span
            key={item.id}
            className={`inline-flex items-center gap-1 truncate ${TONE_CLASSES[item.tone ?? 'neutral']}`}
          >
            <span>{item.label}</span>
            {item.value ? <span className="font-mono">{item.value}</span> : null}
          </span>
        ))}
      </div>
      <div className="flex shrink-0 items-center gap-3">{right}</div>
    </footer>
  );
}
