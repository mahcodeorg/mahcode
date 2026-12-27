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
  const branchLabel = status ? (status.branch ?? 'Detached HEAD') : loading ? '…' : null;
  const actionBtnClass =
    'inline-flex min-h-[44px] items-center gap-1.5 rounded-md border border-border/70 bg-surface px-2.5 text-[11px] font-medium text-fg transition-colors hover:bg-fg/[0.05] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/35 disabled:cursor-not-allowed disabled:opacity-40 sm:min-h-[26px] sm:px-2';

  return (
    <div className="flex shrink-0 flex-col gap-1.5 border-b border-border/60 px-3 py-2 sm:flex-row sm:items-center sm:justify-between sm:gap-2">
      <div className="flex min-w-0 items-center justify-between gap-2 sm:flex-1">
        <div className="flex min-w-0 items-center gap-1.5 text-[12px]">
          <GitBranch size={13} className="shrink-0 text-faint" aria-hidden />
          {branchLabel ? (
            <span className="truncate font-mono text-[12px] font-medium text-fg">
              {branchLabel}
            </span>
          ) : null}
          {baseBranch && branchLabel ? (
            <span className="truncate font-mono text-[11px] text-faint">
              → {baseBranch}
            </span>
          ) : null}
          {status && status.ahead > 0 ? (
            <span className="shrink-0 rounded bg-fg/[0.06] px-1.5 py-0.5 font-mono text-[10px] text-muted">
              ↑{status.ahead}
            </span>
          ) : null}
          {status && status.behind > 0 ? (
            <span className="shrink-0 rounded bg-fg/[0.06] px-1.5 py-0.5 font-mono text-[10px] text-muted">
              ↓{status.behind}
            </span>
          ) : null}
        </div>

        <button
          type="button"
          disabled={loading}
          onClick={onRefresh}
          title="Refresh git status"
          aria-label="Refresh git status"
          className="inline-flex h-11 w-11 shrink-0 items-center justify-center rounded-md text-faint transition-colors hover:bg-fg/[0.07] hover:text-fg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/35 disabled:opacity-40 sm:h-6 sm:w-6"
        >
          <RefreshCw size={12} className={loading ? 'animate-spin' : undefined} aria-hidden />
        </button>
      </div>

      <div className="flex shrink-0 items-center gap-1.5 sm:gap-1">
        <button
          type="button"
          disabled={pushing || loading}
          onClick={onPush}
          className={actionBtnClass}
        >
          <Upload size={11} aria-hidden />
          <span>{pushing ? 'Pushing…' : 'Push'}</span>
        </button>
        {pr ? (
          <a
            href={pr.url}
            target="_blank"
            rel="noopener noreferrer"
            className={actionBtnClass}
          >
            <span>PR #{pr.number}</span>
            <ExternalLink size={10} aria-hidden />
          </a>
        ) : (
          <button
            type="button"
            disabled={creatingPr || loading}
            onClick={onCreatePr}
            className={actionBtnClass}
          >
            {creatingPr ? 'Creating…' : 'Create PR'}
          </button>
        )}
      </div>
    </div>
  );
}
