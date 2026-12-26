import { CircleCheck, Clock, Info, TriangleAlert, type LucideIcon } from 'lucide-react';
import type { ReactNode } from 'react';

const TONES: Record<'calm' | 'ok' | 'waiting' | 'warn', { icon: LucideIcon; className: string }> = {
  calm: { icon: Info, className: 'text-muted' },
  ok: { icon: CircleCheck, className: 'text-success' },
  waiting: { icon: Clock, className: 'text-warn' },
  warn: { icon: TriangleAlert, className: 'text-warn' },
};

/** A small line of state with an icon; the words carry the meaning. */
export function StatusLine({ tone, children }: { tone: keyof typeof TONES; children: ReactNode }) {
  const { icon: Icon, className } = TONES[tone];
  return (
    <p data-tone={tone} className={`flex items-start gap-1.5 text-xs leading-snug ${className}`}>
      <Icon aria-hidden="true" className="mt-px h-3.5 w-3.5 shrink-0" />
      <span className="min-w-0">{children}</span>
    </p>
  );
}
