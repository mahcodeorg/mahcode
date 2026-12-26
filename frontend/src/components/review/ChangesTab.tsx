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
import type { NoteDraft } from './InlineNoteWidget';
import {
  partitionStatusFiles,
  resolveSelectedAfterStatus,
  toFileDiffModels,
  type ChangeEntry,
} from './changesModel';
import { ErrorText } from '../ui/ErrorText';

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
  notes?: ReviewNote[];
  noteDraft?: NoteDraft | null;
}

export interface ChangesTabProps {
  workspaceId: string;
  client?: WorkspaceHttpClient;
  baseBranch?: string;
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
    setStatus: (v: GitStatus | null) => void;
    setPr: (v: PrInfo | null) => void;
    setNotes: (v: ReviewNote[]) => void;
  },
): Promise<void> {
  const reqId = guard.next();
  apply.setLoading(true);
  apply.setLoadError(null);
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
    apply.setLoadError(toGitReviewError(err).message);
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
      setStatus,
      setPr,
      setNotes,
    });
  }, [client, workspaceId]);

  useEffect(() => {
    if (initialSnapshot?.status !== undefined || initialSnapshot?.loadError) return;
    void refresh();
  }, [refresh, initialSnapshot?.status, initialSnapshot?.loadError]);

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

  return (
    <div data-testid="changes-tab" className="flex min-h-0 flex-1 flex-col">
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
          className="flex shrink-0 items-center justify-between gap-2 border-b border-red-200 bg-red-50 px-3 py-1.5 text-[12px] text-red-700 dark:border-red-500/30 dark:bg-red-950/40 dark:text-red-300"
        >
          <span className="truncate">
            <ErrorText text={actionError} />
          </span>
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
