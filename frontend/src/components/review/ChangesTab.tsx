import { Loader2, X } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { GitDiffResponse, GitStatus, PrInfo, ReviewNote } from '../../api/gitReview';
import {
  commitGit, createGitReviewFetchClient, createPr, createReviewNote,
  deleteReviewNote, discardGitPaths, draftCommitMessage, getGitDiff,
  getGitStatus, getPrInfo, listReviewNotes, pushGit, stageGitPaths,
  toGitReviewError, unstageGitPaths,
} from '../../api/gitReviewHttp';
import type { WorkspaceHttpClient } from '../../api/workspacesHttp';
import type { DiffLineTarget } from '../session/tools/DiffView';
import { createLatestRequestGuard, type LatestRequestGuard } from './asyncGuard';
import { ChangesDiffPanel } from './ChangesDiffPanel';
import { ChangesFileList, type SelectedChange } from './ChangesFileList';
import { ChangesHeader } from './ChangesHeader';
import { CommitBox } from './CommitBox';
import { GitUnavailableState, type GitUnavailableKind } from './GitUnavailableState';
import type { NoteDraft } from './InlineNoteWidget';
import {
  partitionStatusFiles,
  resolveSelectedAfterStatus,
  toFileDiffModels,
  type ChangeEntry,
} from './changesModel';
import { ErrorText } from '../ui/ErrorText';

export function toGitUnavailableKind(code?: string): GitUnavailableKind | null {
  if (code === 'git_not_installed' || code === 'not_a_git_repo') return code;
  return null;
}

export interface ChangesTabSnapshot {
  status?: GitStatus | null;
  pr?: PrInfo | null;
  loading?: boolean;
  loadError?: string | null;
  loadErrorCode?: string | null;
  selected?: SelectedChange | null;
  diff?: GitDiffResponse | null;
  diffLoading?: boolean;
  diffError?: string | null;
  commitMessage?: string;
  commitError?: string | null;
  actionError?: string | null;
  notes?: ReviewNote[];
  noteDraft?: NoteDraft | null;
}

export interface ChangesTabProps {
  workspaceId: string;
  client?: WorkspaceHttpClient;
  baseBranch?: string;
  onGitUnavailableChange?: (kind: GitUnavailableKind | null) => void;
  /** Optional initial snapshot for deterministic rendering/tests. */
  initialSnapshot?: ChangesTabSnapshot;
}

const DEFAULT_CLIENT = createGitReviewFetchClient();

/** Loads workspace git status, PR info, and notes with a stale-response / unmount guard. */
export async function loadChangesWithGuard(
  client: WorkspaceHttpClient,
  workspaceId: string,
  guard: LatestRequestGuard,
  apply: {
    setLoading: (v: boolean) => void;
    setLoadError: (v: string | null) => void;
    setLoadErrorCode?: (v: string | null) => void;
    setStatus: (v: GitStatus | null) => void;
    setPr: (v: PrInfo | null) => void;
    setNotes: (v: ReviewNote[]) => void;
  },
): Promise<void> {
  const reqId = guard.next();
  apply.setLoading(true);
  apply.setLoadError(null);
  apply.setLoadErrorCode?.(null);
  try {
    const [nextStatus, nextPr, nextNotes] = await Promise.all([
      getGitStatus(client, workspaceId),
      getPrInfo(client, workspaceId).catch(() => null),
      listReviewNotes(client, workspaceId).catch(() => []),
    ]);
    if (!guard.isCurrent(reqId)) return;
    apply.setStatus(nextStatus);
    apply.setPr(nextPr);
    apply.setNotes(nextNotes);
  } catch (err) {
    if (!guard.isCurrent(reqId)) return;
    const normalized = toGitReviewError(err);
    apply.setLoadError(normalized.message);
    apply.setLoadErrorCode?.(normalized.code ?? null);
  } finally {
    if (guard.isCurrent(reqId)) {
      apply.setLoading(false);
    }
  }
}

/** Loads a single file diff with a stale-response / unmount guard. */
export async function loadDiffWithGuard(
  client: WorkspaceHttpClient,
  workspaceId: string,
  target: SelectedChange,
  guard: LatestRequestGuard,
  apply: {
    setDiffLoading: (v: boolean) => void;
    setDiffError: (v: string | null) => void;
    setDiff: (v: GitDiffResponse | null) => void;
  },
): Promise<void> {
  const reqId = guard.next();
  apply.setDiffLoading(true);
  apply.setDiffError(null);
  try {
    const res = await getGitDiff(client, workspaceId, {
      path: target.path,
      scope: target.scope,
    });
    if (!guard.isCurrent(reqId)) return;
    apply.setDiff(res);
  } catch (err) {
    if (!guard.isCurrent(reqId)) return;
    apply.setDiff(null);
    apply.setDiffError(toGitReviewError(err).message);
  } finally {
    if (guard.isCurrent(reqId)) {
      apply.setDiffLoading(false);
    }
  }
}

/** Changes tab inside `RightPanel`: branch header, staged/unstaged files, inline diff, commit box (§7). */
export function ChangesTab({
  workspaceId,
  client = DEFAULT_CLIENT,
  baseBranch,
  onGitUnavailableChange,
  initialSnapshot,
}: ChangesTabProps) {
  const [status, setStatus] = useState<GitStatus | null>(initialSnapshot?.status ?? null);
  const [pr, setPr] = useState<PrInfo | null>(initialSnapshot?.pr ?? null);
  const [loading, setLoading] = useState<boolean>(
    initialSnapshot?.loading ?? (initialSnapshot?.status === undefined && !initialSnapshot?.loadError && !initialSnapshot?.loadErrorCode),
  );
  const [loadError, setLoadError] = useState<string | null>(initialSnapshot?.loadError ?? null);
  const [loadErrorCode, setLoadErrorCode] = useState<string | null>(initialSnapshot?.loadErrorCode ?? null);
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
  const [notes, setNotes] = useState<ReviewNote[]>(initialSnapshot?.notes ?? []);
  const [noteDraft, setNoteDraft] = useState<NoteDraft | null>(initialSnapshot?.noteDraft ?? null);
  const [noteSaving, setNoteSaving] = useState(false);
  const [noteError, setNoteError] = useState<string | null>(null);
  const refreshGuardRef = useRef<LatestRequestGuard>(createLatestRequestGuard());
  const diffGuardRef = useRef<LatestRequestGuard>(createLatestRequestGuard());

  useEffect(() => {
    const refreshGuard = createLatestRequestGuard();
    const diffGuard = createLatestRequestGuard();
    refreshGuardRef.current = refreshGuard;
    diffGuardRef.current = diffGuard;
    return () => {
      refreshGuard.unmount();
      diffGuard.unmount();
    };
  }, []);

  const refresh = useCallback(async () => {
    await loadChangesWithGuard(client, workspaceId, refreshGuardRef.current, {
      setLoading,
      setLoadError,
      setLoadErrorCode,
      setStatus,
      setPr,
      setNotes,
    });
  }, [client, workspaceId]);

  const gitUnavailableKind = !status ? toGitUnavailableKind(loadErrorCode ?? undefined) : null;

  useEffect(() => {
    onGitUnavailableChange?.(gitUnavailableKind);
  }, [gitUnavailableKind, onGitUnavailableChange]);

  useEffect(() => {
    if (
      initialSnapshot?.status !== undefined ||
      initialSnapshot?.loadError ||
      initialSnapshot?.loadErrorCode
    ) {
      return;
    }
    void refresh();
  }, [refresh, initialSnapshot?.status, initialSnapshot?.loadError, initialSnapshot?.loadErrorCode]);

  const loadDiff = useCallback(
    async (target: SelectedChange) => {
      await loadDiffWithGuard(client, workspaceId, target, diffGuardRef.current, {
        setDiffLoading,
        setDiffError,
        setDiff,
      });
    },
    [client, workspaceId],
  );

  const handleSelectFile = (entry: ChangeEntry) => {
    setNoteDraft(null);
    setNoteError(null);
    if (selected?.path === entry.path && selected?.scope === entry.scope) {
      diffGuardRef.current.invalidate();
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
      if (!refreshGuardRef.current.isMounted()) return;
      setStatus(next);
      if (selected && paths.includes(selected.path)) {
        const nextSelected = resolveSelectedAfterStatus(selected, next.files);
        if (nextSelected) {
          setSelected(nextSelected);
          void loadDiff(nextSelected);
        } else {
          diffGuardRef.current.invalidate();
          setSelected(null);
          setDiff(null);
          setDiffError(null);
          setNoteDraft(null);
          setNoteError(null);
        }
      }
    } catch (err) {
      if (refreshGuardRef.current.isMounted()) {
        setActionError(toGitReviewError(err).message);
      }
    } finally {
      if (refreshGuardRef.current.isMounted()) {
        setBusy(false);
      }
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
      setNoteDraft(null);
      setNoteError(null);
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

  const handleGutterAdd = (target: DiffLineTarget, shiftKey: boolean) => {
    setNoteError(null);
    if (shiftKey && noteDraft) {
      const anchor = noteDraft.startLine ?? noteDraft.line;
      setNoteDraft({
        startLine: Math.min(anchor, target.line),
        line: Math.max(anchor, target.line),
        body: noteDraft.body,
      });
      return;
    }
    setNoteDraft({ startLine: null, line: target.line, body: '' });
  };

  const handleSaveNote = async () => {
    if (!selected || !noteDraft || noteDraft.body.trim().length === 0) return;
    setNoteSaving(true);
    setNoteError(null);
    try {
      const created = await createReviewNote(client, workspaceId, {
        path: selected.path,
        start_line: noteDraft.startLine,
        line: noteDraft.line,
        scope: selected.scope,
        body: noteDraft.body,
      });
      setNotes((prev) => [...prev, created]);
      setNoteDraft(null);
    } catch (err) {
      setNoteError(toGitReviewError(err).message);
    } finally {
      setNoteSaving(false);
    }
  };

  const handleDeleteNote = async (noteId: string) => {
    try {
      await deleteReviewNote(client, noteId);
      setNotes((prev) => prev.filter((n) => n.id !== noteId));
    } catch (err) {
      setActionError(toGitReviewError(err).message);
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
  const fileNotes = useMemo(
    () => (selected ? notes.filter((n) => n.path === selected.path && n.scope === selected.scope) : []),
    [notes, selected],
  );

  if (gitUnavailableKind) {
    return (
      <div data-testid="changes-tab" className="flex min-h-0 min-w-0 flex-1 flex-col">
        <GitUnavailableState
          kind={gitUnavailableKind}
          onRetry={() => void refresh()}
          retrying={loading}
        />
      </div>
    );
  }

  return (
    <div data-testid="changes-tab" className="flex min-h-0 min-w-0 flex-1 flex-col">
      <ChangesHeader
        status={status}
        pr={pr}
        baseBranch={baseBranch}
        loading={loading}
        pushing={pushing}
        creatingPr={creatingPr}
        onRefresh={() => void refresh()}
        onPush={() => void handlePush()}
        onCreatePr={() => void handleCreatePr()}
      />

      {actionError ? (
        <div
          role="alert"
          className="flex shrink-0 items-center justify-between gap-2 border-b border-danger/30 bg-danger/10 px-3 py-1.5 text-[12px] text-danger"
        >
          <span className="truncate">
            <ErrorText text={actionError} />
          </span>
          <button
            type="button"
            aria-label="Dismiss error"
            onClick={() => setActionError(null)}
            className="inline-flex h-11 w-11 shrink-0 items-center justify-center rounded-md hover:bg-danger/15 sm:h-6 sm:w-6"
          >
            <X size={12} aria-hidden />
          </button>
        </div>
      ) : null}

      {/* Scrollable body: file list + inline diff */}
      <div className="scroll-thin min-h-0 min-w-0 flex-1 overflow-y-auto overflow-x-hidden">
        {loading && !status ? (
          <div className="flex items-center gap-2 px-3 py-6 text-[12px] text-muted">
            <Loader2 size={14} className="animate-spin text-faint" aria-hidden />
            <span>Loading changes…</span>
          </div>
        ) : loadError && !status ? (
          <div role="alert" className="px-4 py-6 text-center text-[12px] text-danger">
            <p className="mx-auto max-w-[280px]">{loadError}</p>
            <button
              type="button"
              onClick={() => void refresh()}
              className="mt-3 inline-flex min-h-[44px] items-center rounded-lg border border-border/70 bg-surface px-3 text-[12px] font-medium text-fg transition-colors hover:bg-fg/[0.05] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/35 sm:min-h-[28px]"
            >
              Retry
            </button>
          </div>
        ) : staged.length === 0 && unstaged.length === 0 ? (
          <div className="px-4 py-10 text-center text-[12px] text-faint">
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
          <ChangesDiffPanel
            selected={selected}
            diff={diff}
            diffModels={diffModels}
            diffLoading={diffLoading}
            diffError={diffError}
            fileNotes={fileNotes}
            noteDraft={noteDraft}
            noteSaving={noteSaving}
            noteError={noteError}
            onClose={() => {
              setSelected(null);
              setDiff(null);
              setDiffError(null);
              setNoteDraft(null);
            }}
            onGutterAdd={handleGutterAdd}
            onNoteDraftChange={(body) => setNoteDraft((d) => (d ? { ...d, body } : d))}
            onSaveNote={() => void handleSaveNote()}
            onCancelNote={() => {
              setNoteDraft(null);
              setNoteError(null);
            }}
            onDeleteNote={(id) => void handleDeleteNote(id)}
          />
        ) : null}
      </div>

      {status ? (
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
      ) : null}
    </div>
  );
}
