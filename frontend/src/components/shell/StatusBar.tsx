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
  neutral: 'text-muted',
  ok: 'text-success',
  warn: 'text-warn',
  danger: 'text-danger',
};

/** Bottom status bar for workspace shell (host status, quotas, branch) (§5.6). */
export function StatusBar({ left, right, items = [] }: StatusBarProps) {
  return (
    <footer className="flex h-6 shrink-0 items-center justify-between gap-3 border-t border-border bg-shell px-3 text-2xs text-muted">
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
