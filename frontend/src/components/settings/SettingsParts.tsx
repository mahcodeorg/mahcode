import type { ReactNode } from 'react';

/** Section title + one-line description shown at the top of every settings page. */
export function SectionHeader({ title, description }: { title: string; description?: string }) {
  return (
    <header>
      <h2 className="text-lg font-semibold tracking-tight text-fg">{title}</h2>
      {description && <p className="mt-0.5 text-xs text-muted">{description}</p>}
    </header>
  );
}

/** Titled group: heading above a bordered card whose children are divided rows. */
export function SettingsGroup({ title, children, aside }: { title: string; children: ReactNode; aside?: ReactNode }) {
  return (
    <section className="space-y-2.5" aria-label={title}>
      <div className="flex items-center justify-between gap-2">
        <h3 className="text-xs font-medium text-fg">{title}</h3>
        {aside}
      </div>
      <div className="divide-y divide-border rounded-xl border border-border bg-bg/40">{children}</div>
    </section>
  );
}

/** Label + hint on the left, control on the right (stacked on phones). */
export function SettingRow({ title, hint, children }: { title: string; hint?: ReactNode; children?: ReactNode }) {
  return (
    <div className="flex flex-col gap-2.5 p-3.5 sm:flex-row sm:items-center sm:justify-between">
      <div className="min-w-0">
        <div className="text-sm font-medium text-fg">{title}</div>
        {hint && <div className="text-xs text-muted">{hint}</div>}
      </div>
      {children !== undefined && <div className="flex shrink-0 items-center gap-1.5">{children}</div>}
    </div>
  );
}

export function Notice({ children, tone = 'muted' }: { children: ReactNode; tone?: 'muted' | 'danger' }) {
  return (
    <div
      role={tone === 'danger' ? 'alert' : undefined}
      className={
        tone === 'danger'
          ? 'rounded-lg border border-danger/40 bg-danger/10 px-3 py-2 text-xs text-danger'
          : 'rounded-xl border border-dashed border-border bg-bg/30 px-4 py-4 text-xs text-muted'
      }
    >
      {children}
    </div>
  );
}
