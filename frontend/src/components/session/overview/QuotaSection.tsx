import { clsx } from 'clsx';
import type { AntigravityQuotaSnapshot } from '../../../api/types';
import { AntigravityIcon } from '../../../components/ui/AntigravityIcon';
import { ClaudeCodeIcon } from '../../../components/ui/ClaudeCodeIcon';
import { CodexIcon } from '../../../components/ui/CodexIcon';
import { OpenCodeIcon } from '../../../components/ui/OpenCodeIcon';
import { OverviewRow } from './parts';
import { quotaRows, type QuotaProvider, type QuotaRow } from '../../../session/quotaModel';

const PROVIDER_META: Record<QuotaProvider, { label: string; Icon: typeof AntigravityIcon }> = {
  antigravity: { label: 'Antigravity quota', Icon: AntigravityIcon },
  claude: { label: 'Claude quota', Icon: ClaudeCodeIcon },
  codex: { label: 'Codex quota', Icon: CodexIcon },
  opencode: { label: 'OpenCode Go', Icon: OpenCodeIcon },
};

const TONE_BG: Record<QuotaRow['tone'], string> = {
  good: 'bg-accent',
  warn: 'bg-warn',
  low: 'bg-danger',
};

const TONE_TEXT: Record<QuotaRow['tone'], string> = {
  good: 'text-muted',
  warn: 'text-working-ink',
  low: 'text-danger',
};

/** Slim horizontal progress bar colored by used fraction. */
function LineBar({ fraction, tone, label }: { fraction: number; tone: QuotaRow['tone']; label: string }) {
  const pct = Math.round(Math.min(1, Math.max(0, fraction)) * 100);
  return (
    <div className="mt-1 h-1 w-full overflow-hidden rounded-full bg-fg/10">
      <div
        role="progressbar"
        aria-valuenow={pct}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-label={label}
        style={{ width: `${pct}%` }}
        className={clsx('h-full rounded-full transition-[width] duration-300', TONE_BG[tone])}
      />
    </div>
  );
}

function BucketRow({ row }: { row: QuotaRow }) {
  return (
    <div className="py-0.5" title={row.description ?? row.displayName}>
      <div className="flex items-baseline justify-between gap-2">
        <span className="min-w-0 truncate text-[11px] font-medium text-muted">{row.label}</span>
        <span className="flex shrink-0 items-baseline gap-1.5">
          {row.resetIn && <span className="text-[10px] tabular-nums text-muted">{row.resetIn}</span>}
          <span className={clsx('text-[11px] tabular-nums', TONE_TEXT[row.tone])}>{row.percent}</span>
        </span>
      </div>
      <LineBar fraction={row.fraction} tone={row.tone} label={row.displayName} />
    </div>
  );
}

interface QuotaSectionProps {
  /** Which provider the snapshot belongs to (title + icon). Defaults to Antigravity. */
  provider?: QuotaProvider;
  snapshot: AntigravityQuotaSnapshot | null;
  /** True when the last snapshot was served from cache / is older than the poll interval. */
  stale: boolean;
}

/** Provider quota section (Antigravity or Claude). Renders nothing when the meter is unavailable. Fully data-driven:
 * renders exactly the groups/buckets the API returns (1..N groups, 1..N buckets per group);
 * nothing is hardcoded. */
export function QuotaSection({ provider = 'antigravity', snapshot, stale }: QuotaSectionProps) {
  if (!snapshot?.available || snapshot.groups.length === 0) return null;

  const { label, Icon } = PROVIDER_META[provider];
  const meta = <span className="text-[11px] text-muted">{stale ? 'cached' : 'fresh'}</span>;

  return (
    <div>
      <OverviewRow icon={<Icon className="h-4 w-4 shrink-0" />} label={label} meta={meta} />
      <ul className="pb-0.5" aria-label={`${label} buckets`}>
        {snapshot.groups.map((group) => {
          const rows = quotaRows({ groups: [group] });
          if (rows.length === 0) return null;
          return (
            <li key={group.displayName} className="px-2.5 py-0.5">
              <span className="block text-[11px] font-semibold uppercase tracking-wider text-faint">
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
