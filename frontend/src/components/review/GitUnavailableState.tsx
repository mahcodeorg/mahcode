import { ExternalLink, FolderGit2, RefreshCw } from 'lucide-react';

export type GitUnavailableKind = 'git_not_installed' | 'not_a_git_repo';

export const GIT_DOWNLOAD_URL = 'https://git-scm.com/downloads';

export interface GitUnavailableStateProps {
  kind: GitUnavailableKind;
  onRetry: () => void;
  retrying?: boolean;
}

/**
 * Calm, friendly empty state shown inside the Review Panel when Git is either
 * not installed on the host or the workspace folder is not a Git repository.
 */
export function GitUnavailableState({
  kind,
  onRetry,
  retrying = false,
}: GitUnavailableStateProps) {
  const missingGit = kind === 'git_not_installed';
  const title = missingGit ? 'Git is not installed' : 'Not a Git repository';
  const description = missingGit
    ? 'Install Git to view changes, switch branches, commit, and check pull requests.'
    : 'This folder is not a Git repository. Open or initialize a Git repository to review changes, commit, and check pull requests.';

  return (
    <div
      data-testid={missingGit ? 'git-not-installed-state' : 'not-a-git-repo-state'}
      className="flex flex-1 flex-col items-center justify-center px-6 py-10 text-center"
    >
      <div className="mb-3 flex h-10 w-10 items-center justify-center rounded-xl border border-border/60 bg-fg/[0.04] text-muted">
        <FolderGit2 size={18} aria-hidden />
      </div>

      <h3 className="text-[13px] font-medium text-fg">{title}</h3>
      <p className="mt-1.5 max-w-[260px] text-[12px] leading-relaxed text-muted">
        {description}
      </p>

      <div className="mt-4 flex flex-wrap items-center justify-center gap-2">
        {missingGit ? (
          <a
            href={GIT_DOWNLOAD_URL}
            target="_blank"
            rel="noopener noreferrer"
            className="inline-flex min-h-[44px] items-center justify-center gap-1.5 rounded-lg bg-accent px-3.5 text-[12px] font-medium text-accent-fg transition-colors hover:bg-accent/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40 sm:min-h-[30px]"
          >
            <span>Download Git</span>
            <ExternalLink size={12} aria-hidden />
          </a>
        ) : null}

        <button
          type="button"
          disabled={retrying}
          onClick={onRetry}
          className="inline-flex min-h-[44px] items-center justify-center gap-1.5 rounded-lg border border-border/70 bg-surface px-3.5 text-[12px] font-medium text-fg transition-colors hover:bg-fg/[0.05] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40 disabled:cursor-not-allowed disabled:opacity-50 sm:min-h-[30px]"
        >
          <RefreshCw size={12} className={retrying ? 'animate-spin' : undefined} aria-hidden />
          <span>{retrying ? 'Checking…' : 'Check again'}</span>
        </button>
      </div>
    </div>
  );
}
