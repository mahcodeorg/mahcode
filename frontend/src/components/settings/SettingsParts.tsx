import type { ReactNode } from 'react';

/** Section title + one-line description shown at the top of every settings page. */
export function SectionHeader({
  title,
  description,
  icon,
}: {
  title: string;
  description?: string;
  icon?: ReactNode;
}) {
  return (
    <header className={icon ? 'flex items-start gap-3' : undefined}>
      {icon && <div className="mt-0.5 shrink-0">{icon}</div>}
      <div className="min-w-0">
        <h2 data-section-title className="text-[22px] font-semibold tracking-tight text-fg">{title}</h2>
        {description && <p className="mt-1 text-[13px] leading-relaxed text-muted">{description}</p>}
      </div>
    </header>
  );
}

/** Titled group: heading above a soft tonal card whose children are divided rows. */
export function SettingsGroup({ title, children, aside }: { title: string; children: ReactNode; aside?: ReactNode }) {
  return (
    <section className="space-y-2.5" aria-label={title}>
      <div className="flex items-center justify-between gap-2 px-1">
        <h3 className="text-[11px] font-semibold tracking-[0.06em] text-muted/85 uppercase">{title}</h3>
        {aside}
      </div>
      <div className="overflow-hidden rounded-2xl bg-fg/[0.028] ring-1 ring-fg/[0.055] divide-y divide-fg/[0.055]">
        {children}
      </div>
    </section>
  );
}

/** Label + hint on the left, control on the right (stacked on phones). */
export function SettingRow({ title, hint, children }: { title: string; hint?: ReactNode; children?: ReactNode }) {
  return (
    <div className="flex flex-col gap-2.5 px-4 py-3.5 transition-colors hover:bg-fg/[0.02] sm:flex-row sm:items-center sm:justify-between sm:px-5 max-sm:has-[[role=switch]]:flex-row max-sm:has-[[role=switch]]:items-center max-sm:has-[[role=switch]]:justify-between">
      <div className="min-w-0">
        <div className="text-[13.5px] font-medium text-fg">{title}</div>
        {hint && <div className="mt-0.5 text-[12.5px] leading-snug text-muted">{hint}</div>}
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
          ? 'rounded-2xl bg-danger/10 px-4 py-3.5 text-xs text-danger ring-1 ring-danger/25'
          : 'rounded-2xl bg-fg/[0.025] px-4 py-3.5 text-xs text-muted ring-1 ring-fg/[0.06]'
      }
    >
      {children}
    </div>
  );
}
