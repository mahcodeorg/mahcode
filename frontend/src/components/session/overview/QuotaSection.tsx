import { clsx } from 'clsx';
import { ExternalLink, RefreshCw } from 'lucide-react';
import type { AntigravityQuotaSnapshot, QuotaNote } from '../../../api/types';
import { AntigravityIcon } from '../../../components/ui/AntigravityIcon';
import { ClaudeCodeIcon } from '../../../components/ui/ClaudeCodeIcon';
import { CodexIcon } from '../../../components/ui/CodexIcon';
import { OpenCodeIcon } from '../../../components/ui/OpenCodeIcon';
import { OverviewRow } from './parts';
import { formatCacheAge, formatResetIn, quotaRows, type QuotaProvider, type QuotaRow } from '../../../session/quotaModel';

const PROVIDER_META: Record<QuotaProvider, { label: string; Icon: typeof AntigravityIcon }> = {
  antigravity: { label: 'Antigravity quota', Icon: AntigravityIcon },
  claude: { label: 'Claude quota', Icon: ClaudeCodeIcon },
  codex: { label: 'Codex quota', Icon: CodexIcon },
  opencode: { label: 'OpenCode Go', Icon: OpenCodeIcon },
};

const CLAUDE_USAGE_URL = 'https://claude.ai/settings/usage';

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
function LineBar({
  fraction,
  tone,
  label,
  unconfirmed,
}: {
  fraction: number;
  tone: QuotaRow['tone'];
  label: string;
  unconfirmed?: boolean;
}) {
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
        className={clsx(
          'h-full rounded-full transition-[width] duration-300',
          unconfirmed ? 'bg-warn/60' : TONE_BG[tone],
        )}
      />
    </div>
  );
}

function BucketRow({ row, stale }: { row: QuotaRow; stale: boolean }) {
  const resetPassedExhausted = stale && row.resetPassed && row.fraction >= 1;
  return (
    <div
      className="py-0.5"
      title={
        resetPassedExhausted
          ? `${row.displayName} — reset time has passed; cached data not yet refreshed`
          : (row.description ?? row.displayName)
      }
    >
      <div className="flex items-baseline justify-between gap-2">
        <span className="flex min-w-0 items-center gap-1.5">
          <span className="min-w-0 truncate text-[11px] font-medium text-muted">{row.label}</span>
          {row.multiplier && (
            <span className="shrink-0 rounded bg-accent/15 px-1 text-[10px] font-semibold leading-[14px] text-accent">
              {row.multiplier}
            </span>
          )}
        </span>
        <span className="flex shrink-0 items-baseline gap-1.5">
          {resetPassedExhausted ? (
            <span className="text-[10px] text-working-ink">reset passed</span>
          ) : (
            row.resetIn && <span className="text-[10px] tabular-nums text-muted">{row.resetIn}</span>
          )}
          <span
            className={clsx(
              'text-[11px] tabular-nums',
              resetPassedExhausted ? 'text-muted' : TONE_TEXT[row.tone],
            )}
          >
            {row.percent}
          </span>
        </span>
      </div>
      <LineBar
        fraction={row.fraction}
        tone={row.tone}
        label={row.displayName}
        unconfirmed={resetPassedExhausted}
      />
    </div>
  );
}

function NoteRow({ note }: { note: QuotaNote }) {
  const expiresIn = formatResetIn(note.expiresAt);
  return (
    <li className="flex items-baseline justify-between gap-2 px-2.5 py-0.5 text-[10px] leading-4 text-muted">
      <span className="min-w-0 truncate">
        {note.url ? (
          <a
            href={note.url}
            target="_blank"
            rel="noreferrer"
            className="inline-flex items-center gap-1 text-accent hover:underline"
          >
            {note.label}
            <ExternalLink className="h-2.5 w-2.5 shrink-0" aria-hidden />
          </a>
        ) : (
          <span className="font-medium text-fg/80">{note.label}</span>
        )}
        {note.detail && <span className="ml-1 text-muted">{note.detail}</span>}
      </span>
      {expiresIn && expiresIn !== 'now' && (
        <span className="shrink-0 tabular-nums text-faint">{expiresIn}</span>
      )}
    </li>
  );
}

interface QuotaSectionProps {
  /** Which provider the snapshot belongs to (title + icon). Defaults to Antigravity. */
  provider?: QuotaProvider;
  snapshot: AntigravityQuotaSnapshot | null;
  /** True when the last snapshot was served from cache / is older than the poll interval. */
  stale: boolean;
  /** True while a fetch is currently in flight. */
  loading?: boolean;
  /** Manual refresh callback (triggers a forced refetch for Claude). */
  onRefresh?: () => void;
}

/** Provider quota section (Antigravity, Claude, Codex, or OpenCode Go). Renders nothing when the meter is unavailable. Fully data-driven:
 * renders exactly the groups/buckets the API returns (1..N groups, 1..N buckets per group);
 * nothing is hardcoded. */
export function QuotaSection({
  provider = 'antigravity',
  snapshot,
  stale,
  loading = false,
  onRefresh,
}: QuotaSectionProps) {
  if (!snapshot?.available || snapshot.groups.length === 0) return null;

  const { label, Icon } = PROVIDER_META[provider];
  const cacheAge = stale ? formatCacheAge(snapshot.fetchedAt) : null;
  const statusText = stale ? (cacheAge ? `cached ${cacheAge}` : 'cached') : 'fresh';
  const expiredHint =
    stale && snapshot.error && /expired/i.test(snapshot.error) ? snapshot.error : null;
  const notes = snapshot.notes ?? [];

  const meta = (
    <span className="flex items-center gap-1">
      <span
        className={clsx('text-[11px]', stale ? 'text-working-ink' : 'text-muted')}
        title={snapshot.error ?? undefined}
      >
        {statusText}
      </span>
      {onRefresh && (
        <button
          type="button"
          onClick={onRefresh}
          disabled={loading}
          aria-label={`Refresh ${label}`}
          title={`Refresh ${label}`}
          className="inline-flex h-5 w-5 items-center justify-center rounded text-faint transition-colors hover:bg-fg/[0.07] hover:text-fg focus-visible:bg-fg/[0.07] focus-visible:outline-none disabled:opacity-50"
        >
          <RefreshCw className={clsx('h-3 w-3', loading && 'animate-spin')} aria-hidden />
        </button>
      )}
    </span>
  );

  return (
    <div>
      <OverviewRow icon={<Icon className="h-4 w-4 shrink-0" />} label={label} meta={meta} />
      {expiredHint && (
        <p className="px-2.5 pb-0.5 text-[10px] leading-4 text-working-ink">{expiredHint}</p>
      )}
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
                <BucketRow key={`${group.displayName}|${row.label}`} row={row} stale={stale} />
              ))}
            </li>
          );
        })}
      </ul>
      {notes.length > 0 && (
        <ul className="pb-0.5" aria-label={`${label} notes`}>
          {notes.map((note, idx) => (
            <NoteRow key={`${note.label}-${idx}`} note={note} />
          ))}
        </ul>
      )}
      {provider === 'claude' && (
        <div className="px-2.5 pb-1 pt-0.5">
          <a
            href={CLAUDE_USAGE_URL}
            target="_blank"
            rel="noreferrer"
            className="inline-flex items-center gap-1 text-[10px] text-faint transition-colors hover:text-accent"
          >
            <span>claude.ai/settings/usage</span>
            <ExternalLink className="h-2.5 w-2.5 shrink-0" aria-hidden />
          </a>
        </div>
      )}
    </div>
  );
}

export type { AntigravityQuotaSnapshot };
