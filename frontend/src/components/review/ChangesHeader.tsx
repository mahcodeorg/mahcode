import { ExternalLink, GitBranch, RefreshCw, Upload } from 'lucide-react';
import type { GitStatus, PrInfo } from '../../api/gitReview';

export interface ChangesHeaderProps {
  status: GitStatus | null;
  pr: PrInfo | null;
  baseBranch?: string;
  loading: boolean;
  pushing: boolean;
  creatingPr: boolean;
  onRefresh: () => void;
  onPush: () => void;
  onCreatePr: () => void;
}

/** Branch + ahead/behind + Refresh / Push / PR actions header for `ChangesTab`. */
export function ChangesHeader({
  status,
  pr,
  baseBranch,
  loading,
  pushing,
  creatingPr,
  onRefresh,
  onPush,
  onCreatePr,
}: ChangesHeaderProps) {
  return (
    <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-neutral-200 px-3 py-2 dark:border-white/[0.07]">
      <div className="flex min-w-0 items-center gap-1.5 text-[12px]">
        <GitBranch size={13} className="shrink-0 text-neutral-500 dark:text-neutral-400" />
        <span className="truncate font-mono font-medium text-neutral-900 dark:text-neutral-100">
          {status?.branch ?? (loading ? '…' : 'Detached HEAD')}
        </span>
        {baseBranch ? (
          <span className="truncate font-mono text-[11px] text-neutral-500 dark:text-neutral-400">
            → {baseBranch}
          </span>
        ) : null}
        {status && status.ahead > 0 ? (
          <span className="rounded bg-neutral-100 px-1 font-mono text-[10px] text-neutral-600 dark:bg-white/10 dark:text-neutral-300">
            ↑{status.ahead}
          </span>
        ) : null}
        {status && status.behind > 0 ? (
          <span className="rounded bg-neutral-100 px-1 font-mono text-[10px] text-neutral-600 dark:bg-white/10 dark:text-neutral-300">
            ↓{status.behind}
          </span>
        ) : null}
      </div>

      <div className="flex shrink-0 items-center gap-1">
        <button
          type="button"
          disabled={loading}
          onClick={onRefresh}
          title="Refresh git status"
          aria-label="Refresh git status"
          className="inline-flex h-6 w-6 items-center justify-center rounded text-neutral-500 hover:bg-neutral-200/70 hover:text-neutral-900 disabled:opacity-40 dark:text-neutral-400 dark:hover:bg-white/10 dark:hover:text-neutral-100"
        >
          <RefreshCw size={12} className={loading ? 'animate-spin' : undefined} />
        </button>
        <button
          type="button"
          disabled={pushing || loading}
          onClick={onPush}
          className="inline-flex h-6 items-center gap-1 rounded border border-neutral-200 bg-white px-2 text-[11px] font-medium text-neutral-700 hover:bg-neutral-100 disabled:opacity-40 dark:border-white/15 dark:bg-[#262626] dark:text-neutral-200 dark:hover:bg-white/10"
        >
          <Upload size={11} />
          <span>{pushing ? 'Pushing…' : 'Push'}</span>
        </button>
        {pr ? (
          <a
            href={pr.url}
            target="_blank"
            rel="noreferrer"
            className="inline-flex h-6 items-center gap-1 rounded border border-neutral-200 bg-white px-2 text-[11px] font-medium text-neutral-700 hover:bg-neutral-100 dark:border-white/15 dark:bg-[#262626] dark:text-neutral-200 dark:hover:bg-white/10"
          >
            <span>PR #{pr.number}</span>
            <ExternalLink size={10} />
          </a>
        ) : (
          <button
            type="button"
            disabled={creatingPr || loading}
            onClick={onCreatePr}
            className="inline-flex h-6 items-center rounded border border-neutral-200 bg-white px-2 text-[11px] font-medium text-neutral-700 hover:bg-neutral-100 disabled:opacity-40 dark:border-white/15 dark:bg-[#262626] dark:text-neutral-200 dark:hover:bg-white/10"
          >
            {creatingPr ? 'Creating…' : 'Create PR'}
          </button>
        )}
      </div>
    </div>
  );
}
