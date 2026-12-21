import { AlertTriangle, ExternalLink, GitBranch, Loader2, RefreshCw, Upload, X } from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import type { GitDiffResponse, GitStatus, PrInfo } from '../../api/gitReview';
import {
  commitGit, createGitReviewFetchClient, createPr, discardGitPaths,
  draftCommitMessage, getGitDiff, getGitStatus, getPrInfo, pushGit,
  stageGitPaths, toGitReviewError, unstageGitPaths,
} from '../../api/gitReviewHttp';
import type { WorkspaceHttpClient } from '../../api/workspacesHttp';
import { DiffView } from '../session/tools/DiffView';
import { ChangesFileList, type SelectedChange } from './ChangesFileList';
import { CommitBox } from './CommitBox';
import { partitionStatusFiles, toFileDiffModels, type ChangeEntry } from './changesModel';

export interface ChangesTabSnapshot {
  status?: GitStatus | null;
  pr?: PrInfo | null;
  loading?: boolean;
  loadError?: string | null;
  selected?: SelectedChange | null;
  diff?: GitDiffResponse | null;
  diffLoading?: boolean;
  diffError?: string | null;
  commitMessage?: string;
  commitError?: string | null;
  actionError?: string | null;
}

export interface ChangesTabProps {
  workspaceId: string;
  client?: WorkspaceHttpClient;
  baseBranch?: string;
  /** Optional initial snapshot for deterministic rendering/tests. */
  initialSnapshot?: ChangesTabSnapshot;
}

const DEFAULT_CLIENT = createGitReviewFetchClient();

/** Changes tab inside `RightPanel`: branch header, staged/unstaged files, inline diff, commit box (§7). */
export function ChangesTab({
  workspaceId,
  client = DEFAULT_CLIENT,
  baseBranch,
  initialSnapshot,
}: ChangesTabProps) {
  const [status, setStatus] = useState<GitStatus | null>(initialSnapshot?.status ?? null);
  const [pr, setPr] = useState<PrInfo | null>(initialSnapshot?.pr ?? null);
  const [loading, setLoading] = useState<boolean>(
    initialSnapshot?.loading ?? (initialSnapshot?.status === undefined && !initialSnapshot?.loadError),
  );
  const [loadError, setLoadError] = useState<string | null>(initialSnapshot?.loadError ?? null);
  const [actionError, setActionError] = useState<string | null>(initialSnapshot?.actionError ?? null);
  const [busy, setBusy] = useState(false);

  const [selected, setSelected] = useState<SelectedChange | null>(initialSnapshot?.selected ?? null);
  const [diff, setDiff] = useState<GitDiffResponse | null>(initialSnapshot?.diff ?? null);
  const [diffLoading, setDiffLoading] = useState<boolean>(initialSnapshot?.diffLoading ?? false);
  const [diffError, setDiffError] = useState<string | null>(initialSnapshot?.diffError ?? null);

  const [commitMessage, setCommitMessage] = useState<string>(initialSnapshot?.commitMessage ?? '');
  const [commitError, setCommitError] = useState<string | null>(initialSnapshot?.commitError ?? null);
  const [committing, setCommitting] = useState(false);
  const [drafting, setDrafting] = useState(false);
  const [pushing, setPushing] = useState(false);
  const [creatingPr, setCreatingPr] = useState(false);

  const refresh = useCallback(async () => {
    setLoading(true);
    setLoadError(null);
    try {
      const [nextStatus, nextPr] = await Promise.all([
        getGitStatus(client, workspaceId),
        getPrInfo(client, workspaceId).catch(() => null),
      ]);
      setStatus(nextStatus);
      setPr(nextPr);
    } catch (err) {
      setLoadError(toGitReviewError(err).message);
    } finally {
      setLoading(false);
    }
  }, [client, workspaceId]);

  useEffect(() => {
    if (initialSnapshot?.status !== undefined || initialSnapshot?.loadError) return;
    void refresh();
  }, [refresh, initialSnapshot?.status, initialSnapshot?.loadError]);

  const loadDiff = useCallback(
    async (target: SelectedChange) => {
      setDiffLoading(true);
      setDiffError(null);
      try {
        const res = await getGitDiff(client, workspaceId, {
          path: target.path,
          scope: target.scope,
        });
        setDiff(res);
      } catch (err) {
        setDiff(null);
        setDiffError(toGitReviewError(err).message);
      } finally {
        setDiffLoading(false);
      }
    },
    [client, workspaceId],
  );

  const handleSelectFile = (entry: ChangeEntry) => {
    if (selected?.path === entry.path && selected?.scope === entry.scope) {
      setSelected(null);
      setDiff(null);
      setDiffError(null);
      return;
    }
    const target: SelectedChange = { path: entry.path, scope: entry.scope };
    setSelected(target);
    void loadDiff(target);
  };

  const runPathOp = async (op: (paths: string[]) => Promise<GitStatus>, paths: string[]) => {
    if (paths.length === 0) return;
    setBusy(true);
    setActionError(null);
    try {
      const next = await op(paths);
      setStatus(next);
      if (selected && paths.includes(selected.path)) {
        void loadDiff(selected);
      }
    } catch (err) {
      setActionError(toGitReviewError(err).message);
    } finally {
      setBusy(false);
    }
  };

  const handleCommit = async () => {
    setCommitting(true);
    setCommitError(null);
    try {
      const res = await commitGit(client, workspaceId, { message: commitMessage });
      setStatus(res.status);
      setCommitMessage('');
      setSelected(null);
      setDiff(null);
    } catch (err) {
      setCommitError(toGitReviewError(err).message);
    } finally {
      setCommitting(false);
    }
  };

  const handleDraftMessage = async () => {
    setDrafting(true);
    setCommitError(null);
    try {
      const res = await draftCommitMessage(client, workspaceId);
      setCommitMessage(res.message);
    } catch (err) {
      setCommitError(toGitReviewError(err).message);
    } finally {
      setDrafting(false);
    }
  };

  const handlePush = async () => {
    setPushing(true);
    setActionError(null);
    try {
      const next = await pushGit(client, workspaceId, { set_upstream: status?.branch !== null });
      setStatus(next);
    } catch (err) {
      setActionError(toGitReviewError(err).message);
    } finally {
      setPushing(false);
    }
  };

  const handleCreatePr = async () => {
    setCreatingPr(true);
    setActionError(null);
    try {
      const created = await createPr(client, workspaceId, {});
      setPr(created);
    } catch (err) {
      setActionError(toGitReviewError(err).message);
    } finally {
      setCreatingPr(false);
    }
  };

  const { staged, unstaged } = useMemo(
    () => partitionStatusFiles(status?.files ?? []),
    [status?.files],
  );
  const diffModels = useMemo(
    () => (diff ? toFileDiffModels(diff.diff, selected?.path ?? '') : []),
    [diff, selected?.path],
  );

  return (
    <div data-testid="changes-tab" className="flex min-h-0 flex-1 flex-col">
      {/* Branch header */}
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
            onClick={() => void refresh()}
            title="Refresh git status"
            aria-label="Refresh git status"
            className="inline-flex h-6 w-6 items-center justify-center rounded text-neutral-500 hover:bg-neutral-200/70 hover:text-neutral-900 disabled:opacity-40 dark:text-neutral-400 dark:hover:bg-white/10 dark:hover:text-neutral-100"
          >
            <RefreshCw size={12} className={loading ? 'animate-spin' : undefined} />
          </button>
          <button
            type="button"
            disabled={pushing || loading}
            onClick={() => void handlePush()}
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
              onClick={() => void handleCreatePr()}
              className="inline-flex h-6 items-center rounded border border-neutral-200 bg-white px-2 text-[11px] font-medium text-neutral-700 hover:bg-neutral-100 disabled:opacity-40 dark:border-white/15 dark:bg-[#262626] dark:text-neutral-200 dark:hover:bg-white/10"
            >
              {creatingPr ? 'Creating…' : 'Create PR'}
            </button>
          )}
        </div>
      </div>

      {actionError ? (
        <div
          role="alert"
          className="flex shrink-0 items-center justify-between gap-2 border-b border-red-200 bg-red-50 px-3 py-1.5 text-[12px] text-red-700 dark:border-red-500/30 dark:bg-red-950/40 dark:text-red-300"
        >
          <span className="truncate">{actionError}</span>
          <button type="button" aria-label="Dismiss error" onClick={() => setActionError(null)}>
            <X size={12} />
          </button>
        </div>
      ) : null}

      {/* Scrollable body: file list + inline diff */}
      <div className="min-h-0 flex-1 overflow-y-auto">
        {loading && !status ? (
          <div className="flex items-center gap-2 px-3 py-6 text-[12px] text-neutral-500 dark:text-neutral-400">
            <Loader2 size={14} className="animate-spin" />
            <span>Loading changes…</span>
          </div>
        ) : loadError && !status ? (
          <div role="alert" className="px-3 py-4 text-[12px] text-red-600 dark:text-red-400">
            <p>{loadError}</p>
            <button
              type="button"
              onClick={() => void refresh()}
              className="mt-2 rounded border border-neutral-200 px-2.5 py-1 text-[11px] text-neutral-700 hover:bg-neutral-100 dark:border-white/15 dark:text-neutral-200 dark:hover:bg-white/10"
            >
              Retry
            </button>
          </div>
        ) : staged.length === 0 && unstaged.length === 0 ? (
          <div className="px-3 py-8 text-center text-[12px] text-neutral-500 dark:text-neutral-400">
            Working tree clean
          </div>
        ) : (
          <ChangesFileList
            staged={staged}
            unstaged={unstaged}
            selected={selected}
            busy={busy}
            onSelect={handleSelectFile}
            onStage={(paths) => void runPathOp((p) => stageGitPaths(client, workspaceId, { paths: p }), paths)}
            onUnstage={(paths) => void runPathOp((p) => unstageGitPaths(client, workspaceId, { paths: p }), paths)}
            onDiscard={(paths) => void runPathOp((p) => discardGitPaths(client, workspaceId, { paths: p }), paths)}
          />
        )}

        {selected ? (
          <div data-testid="inline-diff-panel" className="border-t border-neutral-200 dark:border-white/[0.07]">
            <div className="flex items-center justify-between gap-2 bg-neutral-100/80 px-3 py-1.5 text-[11px] dark:bg-white/[0.04]">
              <div className="flex min-w-0 items-center gap-2">
                <span className="truncate font-mono font-medium text-neutral-800 dark:text-neutral-200">
                  {selected.path}
                </span>
                <span className="rounded bg-neutral-200/80 px-1.5 py-0.5 text-[10px] uppercase text-neutral-600 dark:bg-white/10 dark:text-neutral-300">
                  {selected.scope}
                </span>
              </div>
              <button
                type="button"
                aria-label="Close diff"
                onClick={() => {
                  setSelected(null);
                  setDiff(null);
                  setDiffError(null);
                }}
                className="rounded p-0.5 text-neutral-500 hover:bg-neutral-200 hover:text-neutral-900 dark:text-neutral-400 dark:hover:bg-white/10 dark:hover:text-neutral-100"
              >
                <X size={12} />
              </button>
            </div>

            {diffLoading ? (
              <div className="flex items-center gap-2 px-3 py-4 text-[12px] text-neutral-500 dark:text-neutral-400">
                <Loader2 size={13} className="animate-spin" />
                <span>Loading diff…</span>
              </div>
            ) : diffError ? (
              <div role="alert" className="px-3 py-3 text-[12px] text-red-600 dark:text-red-400">
                {diffError}
              </div>
            ) : diff ? (
              <div className="p-2">
                {diff.truncated ? (
                  <div
                    data-testid="diff-truncated-notice"
                    className="mb-2 flex items-center gap-1.5 rounded border border-amber-300 bg-amber-50 px-2.5 py-1 text-[11px] text-amber-800 dark:border-amber-500/30 dark:bg-amber-950/40 dark:text-amber-200"
                  >
                    <AlertTriangle size={12} className="shrink-0" />
                    <span>Diff truncated at 512 KiB.</span>
                  </div>
                ) : null}
                {diffModels.length > 0 ? (
                  <div className="space-y-2">
                    {diffModels.map((model, idx) => (
                      <DiffView key={`${model.path}-${idx}`} file={model} />
                    ))}
                  </div>
                ) : (
                  <div className="px-2 py-3 text-[12px] text-neutral-500 dark:text-neutral-400">
                    No line changes
                  </div>
                )}
              </div>
            ) : null}
          </div>
        ) : null}
      </div>

      <CommitBox
        message={commitMessage}
        stagedCount={staged.length}
        committing={committing}
        drafting={drafting}
        error={commitError}
        onChange={setCommitMessage}
        onSubmit={() => void handleCommit()}
        onDraft={() => void handleDraftMessage()}
      />
    </div>
  );
}
