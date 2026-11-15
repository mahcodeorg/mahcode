import { clsx } from 'clsx';
import { useMemo } from 'react';
import type { AntigravityQuotaSnapshot } from '../../../api/types';
import { AntigravityIcon } from '../../../components/ui/AntigravityIcon';
import { OverviewRow } from './parts';
import { quotaRows, type QuotaRow } from '../../../session/quotaModel';

const TONE_COLOR: Record<QuotaRow['tone'], string> = {
  good: 'stroke-success',
  warn: 'stroke-warn',
  low: 'stroke-danger',
};

/** Compact ring gauge (SVG circle with stroke-dasharray) colored by remaining fraction. */
function Ring({ fraction, tone }: { fraction: number; tone: QuotaRow['tone'] }) {
  const size = 16;
  const r = size / 2 - 2;
  const c = 2 * Math.PI * r;
  const filled = Math.min(1, Math.max(0, fraction)) * c;
  const mid = size / 2;
  return (
    <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} aria-hidden className="shrink-0">
      <circle cx={mid} cy={mid} r={r} fill="none" strokeWidth={2} className="stroke-border/50" />
      <circle
        cx={mid}
        cy={mid}
        r={r}
        fill="none"
        strokeWidth={2}
        strokeLinecap="round"
        strokeDasharray={`${filled} ${c}`}
        transform={`rotate(-90 ${mid} ${mid})`}
        className={clsx(TONE_COLOR[tone], 'transition-[stroke-dasharray] duration-300')}
      />
    </svg>
  );
}

function BucketRow({ row }: { row: QuotaRow }) {
  return (
    <li className="px-2.5 pt-0.5 pb-1">
      <div className="flex items-start gap-2.5">
        <div className="min-w-0 flex-1">
          <div className="text-xs font-medium text-fg truncate" title={row.displayName}>
            {row.displayName}
          </div>
          {row.description && (
            <div className="text-[11px] leading-[16px] text-muted" title={row.description}>
              {row.description}
            </div>
          )}
        </div>
        <div className="flex shrink-0 flex-col items-end gap-0.5">
          <span className="text-[11px] font-mono tabular-nums text-fg">{row.percent}</span>
          <Ring fraction={row.fraction} tone={row.tone} />
        </div>
      </div>
    </li>
  );
}

interface QuotaSectionProps {
  snapshot: AntigravityQuotaSnapshot | null;
  /** True when the last snapshot was served from cache / is older than the poll interval. */
  stale: boolean;
}

/** Antigravity quota section. Renders nothing when the meter is unavailable. Fully data-driven:
 * renders exactly the groups/buckets the API returns (1..N groups, 1..N buckets per group);
 * nothing is hardcoded. */
export function QuotaSection({ snapshot, stale }: QuotaSectionProps) {
  if (!snapshot?.available || snapshot.groups.length === 0) return null;

  const meta = useMemo(() => {
    if (stale) return <span className="text-[11px] text-muted">cached</span>;
    return <span className="text-[11px] text-muted">fresh</span>;
  }, [stale]);

  return (
    <div>
      <OverviewRow icon={<AntigravityIcon className="h-4 w-4 shrink-0" />} label="Antigravity quota" meta={meta} />
      <ul className="pb-0.5" aria-label="Antigravity quota buckets">
        {snapshot.groups.map((group) => {
          const rows = quotaRows({ groups: [group] });
          if (rows.length === 0) return null;
          return (
            <li key={group.displayName} className="px-2.5 pt-0.5 pb-0.5">
              <span className="block text-[10px] font-semibold uppercase tracking-wider text-faint">
                {group.displayName}
              </span>
              {rows.map((row) => (
                <BucketRow key={`${group.displayName}|${row.label}`} row={row} />
              ))}
            </li>
          );
        })}
      </ul>
    </div>
  );
}

export type { AntigravityQuotaSnapshot };
