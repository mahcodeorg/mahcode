import { Loader2, RefreshCw, Send, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { ReviewNote } from '../../api/gitReview';
import {
  createGitReviewFetchClient,
  deleteReviewNote,
  listReviewNotes,
  sendReviewNotes,
  toGitReviewError,
} from '../../api/gitReviewHttp';
import type { WorkspaceHttpClient } from '../../api/workspacesHttp';
import { createLatestRequestGuard, type LatestRequestGuard } from './asyncGuard';

export interface NotesTabSnapshot {
  notes?: ReviewNote[];
  loading?: boolean;
  error?: string | null;
  sending?: boolean;
}

export interface NotesTabProps {
  workspaceId: string;
  client?: WorkspaceHttpClient;
  focusedSessionId?: string | null;
  onOpenSession?: (sessionId: string) => void;
  initialSnapshot?: NotesTabSnapshot;
}

const DEFAULT_CLIENT = createGitReviewFetchClient();

/** Formats line/range label for a review note (e.g. `40-44` or `12`). */
export function formatNoteLineRange(note: Pick<ReviewNote, 'start_line' | 'line'>): string {
  return note.start_line !== null && note.start_line !== note.line
    ? `${note.start_line}-${note.line}`
    : String(note.line);
}

/** Formats review notes into a single user message matching §4.2. */
export function formatNotesForAgent(notes: readonly ReviewNote[]): string {
  const blocks = notes.map((note) => {
    const lineHeader =
      note.start_line !== null && note.start_line !== note.line
        ? `Lines: ${note.start_line}-${note.line}`
        : `Line: ${note.line}`;
    return `File: ${note.path}\n${lineHeader}\nNote: "${note.body.trim()}"`;
  });
  return `Review notes on the current changes:\n\n${blocks.join('\n\n')}`;
}

/** Loads notes with a stale-response / unmount guard. */
export async function loadNotesWithGuard(
  client: WorkspaceHttpClient,
  workspaceId: string,
  guard: LatestRequestGuard,
  apply: {
    setLoading: (v: boolean) => void;
    setError: (v: string | null) => void;
    setNotes: (v: ReviewNote[]) => void;
  },
): Promise<void> {
  const reqId = guard.next();
  apply.setLoading(true);
  apply.setError(null);
  try {
    const next = await listReviewNotes(client, workspaceId);
    if (!guard.isCurrent(reqId)) return;
    apply.setNotes(next);
  } catch (err) {
    if (!guard.isCurrent(reqId)) return;
    apply.setError(toGitReviewError(err).message);
  } finally {
    if (guard.isCurrent(reqId)) {
      apply.setLoading(false);
    }
  }
}

/** Notes tab inside `RightPanel`: review notes list, delete, and "Send N notes to agent" (§7). */
export function NotesTab({
  workspaceId,
  client = DEFAULT_CLIENT,
  focusedSessionId,
  onOpenSession,
  initialSnapshot,
}: NotesTabProps) {
  const [notes, setNotes] = useState<ReviewNote[]>(initialSnapshot?.notes ?? []);
  const [loading, setLoading] = useState<boolean>(
    initialSnapshot?.loading ?? (initialSnapshot?.notes === undefined && !initialSnapshot?.error),
  );
  const [error, setError] = useState<string | null>(initialSnapshot?.error ?? null);
  const [deletingId, setDeletingId] = useState<string | null>(null);
  const [sending, setSending] = useState<boolean>(initialSnapshot?.sending ?? false);
  const guardRef = useRef<LatestRequestGuard>(createLatestRequestGuard());

  useEffect(() => {
    const guard = createLatestRequestGuard();
    guardRef.current = guard;
    return () => {
      guard.unmount();
    };
  }, []);

  const refresh = useCallback(async () => {
    await loadNotesWithGuard(client, workspaceId, guardRef.current, {
      setLoading,
      setError,
      setNotes,
    });
  }, [client, workspaceId]);

  useEffect(() => {
    if (initialSnapshot?.notes !== undefined || initialSnapshot?.error) return;
    void refresh();
  }, [refresh, initialSnapshot?.notes, initialSnapshot?.error]);

  const handleDelete = async (noteId: string) => {
    setDeletingId(noteId);
    setError(null);
    try {
      await deleteReviewNote(client, noteId);
      if (!guardRef.current.isMounted()) return;
      setNotes((prev) => prev.filter((n) => n.id !== noteId));
    } catch (err) {
      if (guardRef.current.isMounted()) {
        setError(toGitReviewError(err).message);
      }
    } finally {
      if (guardRef.current.isMounted()) {
        setDeletingId(null);
      }
    }
  };

  const unsentNotes = useMemo(() => notes.filter((n) => n.sent_at === null), [notes]);
  const sendCount = unsentNotes.length;

  const handleSendToAgent = async () => {
    if (sendCount === 0 || sending) return;
    setSending(true);
    setError(null);
    try {
      const body = focusedSessionId ? { session_id: focusedSessionId } : { new_session: {} };
      const res = await sendReviewNotes(client, workspaceId, body);
      if (!guardRef.current.isMounted()) return;
      await refresh();
      if (!guardRef.current.isMounted()) return;
      onOpenSession?.(res.session_id);
    } catch (err) {
      if (guardRef.current.isMounted()) {
        setError(toGitReviewError(err).message);
      }
    } finally {
      if (guardRef.current.isMounted()) {
        setSending(false);
      }
    }
  };

  return (
    <div data-testid="notes-tab" className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 items-center justify-between gap-2 border-b border-border/60 px-3 py-2">
        <span className="text-[12px] font-medium text-muted">
          {notes.length} {notes.length === 1 ? 'note' : 'notes'}
        </span>
        <button
          type="button"
          disabled={loading}
          onClick={() => void refresh()}
          title="Refresh notes"
          aria-label="Refresh notes"
          className="inline-flex h-11 w-11 items-center justify-center rounded-md text-faint transition-colors hover:bg-fg/[0.07] hover:text-fg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/35 disabled:opacity-40 sm:h-6 sm:w-6"
        >
          <RefreshCw size={12} className={loading ? 'animate-spin' : undefined} aria-hidden />
        </button>
      </div>

      {error ? (
        <div role="alert" data-testid="notes-error" className="shrink-0 border-b border-danger/30 bg-danger/10 px-3 py-1.5 text-[12px] text-danger">
          {error}
        </div>
      ) : null}

      <div className="scroll-thin min-h-0 flex-1 overflow-y-auto">
        {loading && notes.length === 0 ? (
          <div className="flex items-center gap-2 px-3 py-6 text-[12px] text-muted">
            <Loader2 size={14} className="animate-spin text-faint" aria-hidden />
            <span>Loading notes…</span>
          </div>
        ) : notes.length === 0 ? (
          <div data-testid="notes-empty" className="px-4 py-10 text-center text-[12px] text-faint">
            No review notes yet. Hover a line in Changes to add one.
          </div>
        ) : (
          <ul className="divide-y divide-fg/[0.04]">
            {notes.map((note) => (
              <li key={note.id} className="px-3 py-2.5 text-[12px] transition-colors hover:bg-fg/[0.03]">
                <div className="flex items-center justify-between gap-2">
                  <div className="flex min-w-0 items-center gap-1.5">
                    <span className="truncate font-mono text-[11px] font-medium text-fg">
                      {note.path}:{formatNoteLineRange(note)}
                    </span>
                    {note.sent_at !== null ? (
                      <span className="rounded bg-fg/[0.06] px-1.5 py-0.5 text-[10px] text-faint">
                        Sent
                      </span>
                    ) : null}
                  </div>
                  <button
                    type="button"
                    disabled={deletingId === note.id}
                    aria-label={`Delete note ${note.id}`}
                    onClick={() => void handleDelete(note.id)}
                    className="inline-flex h-11 w-11 shrink-0 items-center justify-center rounded-md text-faint transition-colors hover:bg-danger/10 hover:text-danger focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/35 disabled:opacity-40 sm:h-6 sm:w-6"
                  >
                    <Trash2 size={12} aria-hidden />
                  </button>
                </div>
                <p className="mt-1 whitespace-pre-wrap text-[12px] leading-relaxed text-muted">
                  {note.body}
                </p>
              </li>
            ))}
          </ul>
        )}
      </div>

      <div className="shrink-0 border-t border-border/60 bg-panel p-2.5">
        <button
          type="button"
          disabled={sendCount === 0 || sending}
          onClick={() => void handleSendToAgent()}
          className="inline-flex min-h-[44px] w-full items-center justify-center gap-1.5 rounded-lg bg-accent px-3 text-[12px] font-medium text-accent-fg transition-colors hover:bg-accent/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40 disabled:cursor-not-allowed disabled:opacity-40 sm:min-h-[32px]"
        >
          <Send size={12} aria-hidden />
          <span>
            {sending
              ? 'Sending…'
              : `Send ${sendCount} ${sendCount === 1 ? 'note' : 'notes'} to agent`}
          </span>
        </button>
      </div>
    </div>
  );
}
