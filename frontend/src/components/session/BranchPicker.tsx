import { clsx } from 'clsx';
import { Check, ChevronDown, GitBranch, GitFork } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import type { ApiClient } from '../../api/http';
import { ApiError } from '../../api/errors';
import type { SessionGitStatus, SessionRecord } from '../../api/types';
import { Popover } from '../ui/Popover';

function formatBranchError(err: unknown, fallback: string): string {
  if (err instanceof ApiError) {
    if (err.code === 'git_not_installed') return 'Git is not installed on this machine.';
    if (err.code === 'not_a_git_repo' || err.code === 'not_git') {
      return 'This folder is not a Git repository.';
    }
    return err.detail ?? err.message;
  }
  return err instanceof Error ? err.message : fallback;
}

export function BranchPicker({
  api,
  sessionId,
  disabled,
  running,
  workingDir,
  onSessionChanged,
  onSelectSession,
}: {
  api: ApiClient;
  sessionId: string;
  disabled?: boolean;
  running: boolean;
  workingDir?: string | null;
  onSessionChanged: (session: SessionRecord) => void;
  onSelectSession?: (id: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const [status, setStatus] = useState<SessionGitStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const reqIdRef = useRef(0);

  const refresh = useCallback(async () => {
    const reqId = ++reqIdRef.current;
    try {
      const next = await api.getSessionGit(sessionId);
      if (reqId !== reqIdRef.current) return;
      setStatus(next);
      setError(null);
    } catch {
      if (reqId !== reqIdRef.current) return;
      // Older daemons without /git endpoint stay quiet; picker hides when status is null.
    }
  }, [api, sessionId]);

  useEffect(() => {
    reqIdRef.current += 1;
    setStatus(null);
    setOpen(false);
    setBusy(false);
    setError(null);
    void refresh();
    return () => {
      reqIdRef.current += 1;
    };
  }, [sessionId, refresh]);

  useEffect(() => {
    void refresh();
  }, [workingDir, refresh]);

  useEffect(() => {
    if (open) void refresh();
  }, [open, refresh]);

  if (!status?.is_git_repo) return null;

  const currentLabel = status.current_branch ?? 'detached';
  const actionDisabled = disabled || running || busy;

  const checkout = async (branch: string) => {
    if (actionDisabled || branch === status.current_branch) return;
    const reqId = ++reqIdRef.current;
    setBusy(true);
    setError(null);
    try {
      const next = await api.checkoutSessionBranch(sessionId, branch);
      if (reqId !== reqIdRef.current) return;
      setStatus(next);
      setOpen(false);
    } catch (err) {
      if (reqId !== reqIdRef.current) return;
      setError(formatBranchError(err, 'Failed to switch branch'));
    } finally {
      if (reqId === reqIdRef.current) setBusy(false);
    }
  };

  const createWorktree = async () => {
    if (actionDisabled) return;
    const reqId = ++reqIdRef.current;
    setBusy(true);
    setError(null);
    try {
      const res = await api.createSessionWorktree(sessionId, {
        base_branch: status.current_branch ?? undefined,
      });
      if (reqId !== reqIdRef.current) return;
      setStatus(res.git);
      onSessionChanged(res.session);
      if (res.created_new_session && onSelectSession) {
        onSelectSession(res.session.id);
      }
      setOpen(false);
    } catch (err) {
      if (reqId !== reqIdRef.current) return;
      setError(formatBranchError(err, 'Failed to create worktree'));
    } finally {
      if (reqId === reqIdRef.current) setBusy(false);
    }
  };

  return (
    <div className="relative flex min-w-0 shrink items-center">
      <button
        ref={triggerRef}
        type="button"
        disabled={disabled}
        onClick={() => setOpen((v) => !v)}
        aria-haspopup="listbox"
        aria-expanded={open}
        title={status.is_worktree ? `Isolated worktree: ${status.working_dir}` : `Branch: ${currentLabel}`}
        className={clsx(
          'flex min-w-0 max-w-[140px] sm:max-w-[160px] items-center gap-1 rounded-md px-2 py-1 text-xs transition-colors',
          'text-muted hover:bg-surface-2 hover:text-text',
          status.is_worktree && 'text-accent',
          disabled && 'opacity-50 pointer-events-none',
        )}
      >
        {status.is_worktree ? (
          <GitFork className="h-3.5 w-3.5 shrink-0" />
        ) : (
          <GitBranch className="h-3.5 w-3.5 shrink-0" />
        )}
        <span className="truncate font-mono">{currentLabel}</span>
        <ChevronDown className="h-3 w-3 shrink-0 opacity-70" />
      </button>

      {open && (
        <Popover
          anchorRef={triggerRef}
          onClose={() => {
            setOpen(false);
            setError(null);
          }}
          side="up"
          align="start"
          width={280}
          maxHeight={340}
          label="Branch and worktree"
        >
          <div className="flex flex-col text-xs">
            <div className="flex items-center justify-between border-b border-border px-3 py-2 text-[11px] text-muted">
              <span className="truncate">
                {status.is_worktree ? 'Isolated worktree' : 'Checkout branch'}
              </span>
              {status.is_dirty && (
                <span className="shrink-0 rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] text-amber-400">
                  uncommitted
                </span>
              )}
            </div>

            {error && (
              <div role="alert" className="border-b border-border bg-red-500/10 px-3 py-2 text-[11px] text-red-400">
                {error}
              </div>
            )}

            <div role="listbox" aria-label="Local branches" className="max-h-48 overflow-y-auto py-1">
              {status.branches.map((branch) => {
                const active = branch === status.current_branch;
                return (
                  <button
                    key={branch}
                    type="button"
                    role="option"
                    aria-selected={active}
                    disabled={actionDisabled || active}
                    onClick={() => void checkout(branch)}
                    className={clsx(
                      'flex w-full items-center justify-between gap-2 px-3 py-1.5 text-left transition-colors',
                      active
                        ? 'bg-surface-2 text-text font-medium'
                        : 'text-muted hover:bg-surface-2 hover:text-text',
                      actionDisabled && !active && 'opacity-50 cursor-not-allowed',
                    )}
                  >
                    <span className="flex min-w-0 items-center gap-2">
                      <GitBranch className="h-3.5 w-3.5 shrink-0 opacity-70" />
                      <span className="truncate font-mono">{branch}</span>
                    </span>
                    {active && <Check className="h-3.5 w-3.5 shrink-0 text-accent" />}
                  </button>
                );
              })}
            </div>

            <div className="border-t border-border p-1">
              <button
                type="button"
                disabled={actionDisabled}
                onClick={() => void createWorktree()}
                className={clsx(
                  'flex w-full items-start gap-2.5 rounded-md px-2.5 py-2 text-left transition-colors',
                  'hover:bg-surface-2 text-text',
                  actionDisabled && 'opacity-50 cursor-not-allowed',
                )}
              >
                <GitFork className="mt-0.5 h-3.5 w-3.5 shrink-0 text-accent" />
                <span className="min-w-0">
                  <span className="block font-medium">Work in a New Worktree</span>
                  <span className="block text-[11px] text-muted">
                    {status.has_messages || status.is_worktree
                      ? 'Opens a new session in an isolated worktree'
                      : 'Keeps your checkout untouched'}
                  </span>
                </span>
              </button>
            </div>
          </div>
        </Popover>
      )}
    </div>
  );
}
