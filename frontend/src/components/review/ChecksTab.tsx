import { CheckCircle2, Clock, ExternalLink, Loader2, RefreshCw, Sparkles, XCircle } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { PrCheck, PrInfo } from '../../api/gitReview';
import {
  createGitReviewFetchClient,
  fixPrChecks,
  getPrChecks,
  getPrInfo,
  toGitReviewError,
} from '../../api/gitReviewHttp';
import type { WorkspaceHttpClient } from '../../api/workspacesHttp';
import { createLatestRequestGuard, type LatestRequestGuard } from './asyncGuard';

export interface ChecksTabSnapshot {
  pr?: PrInfo | null;
  checks?: PrCheck[];
  loading?: boolean;
  error?: string | null;
  fixError?: string | null;
  fixing?: boolean;
}

export interface ChecksTabProps {
  workspaceId: string;
  client?: WorkspaceHttpClient;
  focusedSessionId?: string | null;
  onOpenSession?: (sessionId: string) => void;
  initialSnapshot?: ChecksTabSnapshot;
}

const DEFAULT_CLIENT = createGitReviewFetchClient();

const FAILING_CONCLUSIONS = new Set([
  'FAILURE',
  'TIMED_OUT',
  'CANCELLED',
  'ACTION_REQUIRED',
  'STARTUP_FAILURE',
  'STALE',
]);

const PASSING_CONCLUSIONS = new Set(['SUCCESS', 'NEUTRAL', 'SKIPPED']);

export type CheckOutcome = 'pass' | 'fail' | 'pending';

/** Maps a `PrCheck` status/conclusion pair to `pass`, `fail`, or `pending`. */
export function classifyCheckOutcome(check: PrCheck): CheckOutcome {
  const conc = (check.conclusion ?? '').toUpperCase();
  const state = check.state.toUpperCase();
  if (FAILING_CONCLUSIONS.has(conc) || state === 'FAILURE' || state === 'ERROR') {
    return 'fail';
  }
  if (PASSING_CONCLUSIONS.has(conc) || state === 'SUCCESS') {
    return 'pass';
  }
  return 'pending';
}

/** Formats failing PR checks into an agent prompt for "Fix with agent". */
export function formatFixChecksPrompt(pr: PrInfo, failingChecks: readonly PrCheck[]): string {
  const lines = failingChecks.map((c) => {
    const reason = c.conclusion ?? c.state;
    return c.url ? `- ${c.name} (${reason}): ${c.url}` : `- ${c.name} (${reason})`;
  });
  return `Fix the failing CI checks on PR #${pr.number} (${pr.url}):\n\n${lines.join('\n')}`;
}

function CheckStatusIcon({ outcome }: { outcome: CheckOutcome }) {
  if (outcome === 'pass') {
    return <CheckCircle2 size={14} className="shrink-0 text-emerald-600 dark:text-emerald-400" />;
  }
  if (outcome === 'fail') {
    return <XCircle size={14} className="shrink-0 text-red-600 dark:text-red-400" />;
  }
  return <Clock size={14} className="shrink-0 text-amber-600 dark:text-amber-400" />;
}

/** Loads PR info and checks with a stale-response / unmount guard. */
export async function loadChecksWithGuard(
  client: WorkspaceHttpClient,
  workspaceId: string,
  guard: LatestRequestGuard,
  apply: {
    setLoading: (v: boolean) => void;
    setError: (v: string | null) => void;
    setPr: (v: PrInfo | null) => void;
    setChecks: (v: PrCheck[]) => void;
  },
): Promise<void> {
  const reqId = guard.next();
  apply.setLoading(true);
  apply.setError(null);
  try {
    const nextPr = await getPrInfo(client, workspaceId);
    if (!guard.isCurrent(reqId)) return;
    apply.setPr(nextPr);
    if (nextPr) {
      const nextChecks = await getPrChecks(client, workspaceId);
      if (!guard.isCurrent(reqId)) return;
      apply.setChecks(nextChecks);
    } else {
      apply.setChecks([]);
    }
  } catch (err) {
    if (!guard.isCurrent(reqId)) return;
    apply.setError(toGitReviewError(err).message);
  } finally {
    if (guard.isCurrent(reqId)) {
      apply.setLoading(false);
    }
  }
}

/** Checks tab inside `RightPanel`: PR summary, check list, and "Fix with agent" (§7). */
export function ChecksTab({
  workspaceId,
  client = DEFAULT_CLIENT,
  focusedSessionId,
  onOpenSession,
  initialSnapshot,
}: ChecksTabProps) {
  const [pr, setPr] = useState<PrInfo | null>(initialSnapshot?.pr ?? null);
  const [checks, setChecks] = useState<PrCheck[]>(initialSnapshot?.checks ?? []);
  const [loading, setLoading] = useState<boolean>(
    initialSnapshot?.loading ??
      (initialSnapshot?.pr === undefined &&
        initialSnapshot?.checks === undefined &&
        !initialSnapshot?.error),
  );
  const [error, setError] = useState<string | null>(initialSnapshot?.error ?? null);
  const [fixing, setFixing] = useState<boolean>(initialSnapshot?.fixing ?? false);
  const [fixError, setFixError] = useState<string | null>(initialSnapshot?.fixError ?? null);
  const guardRef = useRef<LatestRequestGuard>(createLatestRequestGuard());

  useEffect(() => {
    const guard = createLatestRequestGuard();
    guardRef.current = guard;
    return () => {
      guard.unmount();
    };
  }, []);

  const refresh = useCallback(async () => {
    await loadChecksWithGuard(client, workspaceId, guardRef.current, {
      setLoading,
      setError,
      setPr,
      setChecks,
    });
  }, [client, workspaceId]);

  useEffect(() => {
    if (
      initialSnapshot?.pr !== undefined ||
      initialSnapshot?.checks !== undefined ||
      initialSnapshot?.error
    ) {
      return;
    }
    void refresh();
  }, [refresh, initialSnapshot?.pr, initialSnapshot?.checks, initialSnapshot?.error]);

  const failingChecks = useMemo(
    () => checks.filter((c) => classifyCheckOutcome(c) === 'fail'),
    [checks],
  );

  const handleFixWithAgent = async () => {
    if (fixing) return;
    setFixing(true);
    setFixError(null);
    try {
      const res = await fixPrChecks(
        client,
        workspaceId,
        focusedSessionId ? { session_id: focusedSessionId } : {},
      );
      if (!guardRef.current.isMounted()) return;
      onOpenSession?.(res.session_id);
    } catch (err) {
      if (guardRef.current.isMounted()) {
        setFixError(toGitReviewError(err).message);
      }
    } finally {
      if (guardRef.current.isMounted()) {
        setFixing(false);
      }
    }
  };

  if (loading && !pr && checks.length === 0) {
    return (
      <div className="flex items-center gap-2 px-3 py-6 text-[12px] text-neutral-500 dark:text-neutral-400">
        <Loader2 size={14} className="animate-spin" />
        <span>Loading PR checks…</span>
      </div>
    );
  }

  if (error) {
    return (
      <div role="alert" data-testid="checks-error" className="px-3 py-4 text-[12px] text-red-600 dark:text-red-400">
        <p>{error}</p>
        <button
          type="button"
          onClick={() => void refresh()}
          className="mt-2 rounded border border-neutral-200 px-2.5 py-1 text-[11px] text-neutral-700 hover:bg-neutral-100 dark:border-white/15 dark:text-neutral-200 dark:hover:bg-white/10"
        >
          Retry
        </button>
      </div>
    );
  }

  if (!pr) {
    return (
      <div data-testid="checks-empty" className="px-3 py-8 text-center text-[12px] text-neutral-500 dark:text-neutral-400">
        No pull request for this branch.
      </div>
    );
  }

  return (
    <div data-testid="checks-tab" className="flex min-h-0 flex-1 flex-col">
      {/* PR summary */}
      <div className="flex shrink-0 items-center justify-between gap-2 border-b border-neutral-200 px-3 py-2 dark:border-white/[0.07]">
        <div className="min-w-0">
          <div className="flex items-center gap-2 text-[12px]">
            <a
              href={pr.url}
              target="_blank"
              rel="noreferrer"
              className="inline-flex items-center gap-1 font-medium text-neutral-900 hover:underline dark:text-neutral-100"
            >
              <span>PR #{pr.number}</span>
              <ExternalLink size={11} />
            </a>
            <span className="rounded bg-neutral-100 px-1.5 py-0.5 text-[10px] font-medium uppercase text-neutral-700 dark:bg-white/10 dark:text-neutral-300">
              {pr.state}
            </span>
          </div>
          <p className="mt-0.5 truncate text-[11px] text-neutral-500 dark:text-neutral-400">
            {pr.checks_summary}
          </p>
        </div>

        <button
          type="button"
          disabled={loading}
          onClick={() => void refresh()}
          title="Refresh checks"
          aria-label="Refresh checks"
          className="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded text-neutral-500 hover:bg-neutral-200/70 hover:text-neutral-900 disabled:opacity-40 dark:text-neutral-400 dark:hover:bg-white/10 dark:hover:text-neutral-100"
        >
          <RefreshCw size={12} className={loading ? 'animate-spin' : undefined} />
        </button>
      </div>

      {/* Check list */}
      <div className="min-h-0 flex-1 overflow-y-auto">
        {checks.length === 0 ? (
          <div className="px-3 py-6 text-center text-[12px] text-neutral-500 dark:text-neutral-400">
            No checks reported yet.
          </div>
        ) : (
          <ul className="divide-y divide-neutral-100 dark:divide-white/[0.04]">
            {checks.map((check) => {
              const outcome = classifyCheckOutcome(check);
              const label = check.conclusion ?? check.state;
              return (
                <li
                  key={check.name}
                  className="flex items-center justify-between gap-2 px-3 py-2 text-[12px]"
                >
                  <div className="flex min-w-0 items-center gap-2">
                    <CheckStatusIcon outcome={outcome} />
                    <span className="truncate font-medium text-neutral-900 dark:text-neutral-100">
                      {check.name}
                    </span>
                  </div>
                  <div className="flex shrink-0 items-center gap-2">
                    <span className="text-[11px] text-neutral-500 dark:text-neutral-400">
                      {label}
                    </span>
                    {check.url ? (
                      <a
                        href={check.url}
                        target="_blank"
                        rel="noreferrer"
                        aria-label={`Open ${check.name} details`}
                        className="text-neutral-400 hover:text-neutral-700 dark:hover:text-neutral-200"
                      >
                        <ExternalLink size={12} />
                      </a>
                    ) : null}
                  </div>
                </li>
              );
            })}
          </ul>
        )}
      </div>

      {failingChecks.length > 0 ? (
        <div className="shrink-0 border-t border-neutral-200 p-2.5 dark:border-white/[0.07]">
          {fixError ? (
            <div
              role="alert"
              data-testid="checks-fix-error"
              className="mb-2 rounded border border-red-200 bg-red-50 px-2.5 py-1.5 text-[12px] text-red-700 dark:border-red-500/30 dark:bg-red-950/40 dark:text-red-300"
            >
              {fixError}
            </div>
          ) : null}
          <button
            type="button"
            disabled={fixing}
            onClick={() => void handleFixWithAgent()}
            className="inline-flex h-8 w-full items-center justify-center gap-1.5 rounded-md bg-accent px-3 text-[12px] font-medium text-accent-fg transition-colors hover:bg-accent/90 disabled:cursor-not-allowed disabled:opacity-40"
          >
            <Sparkles size={13} />
            <span>{fixing ? 'Starting agent…' : 'Fix with agent'}</span>
          </button>
        </div>
      ) : null}
    </div>
  );
}
