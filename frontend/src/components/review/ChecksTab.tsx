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
import { toGitUnavailableKind } from './ChangesTab';
import { GitUnavailableState, type GitUnavailableKind } from './GitUnavailableState';

export interface ChecksTabSnapshot {
  pr?: PrInfo | null;
  checks?: PrCheck[];
  loading?: boolean;
  error?: string | null;
  errorCode?: string | null;
  fixError?: string | null;
  fixing?: boolean;
}

export interface ChecksTabProps {
  workspaceId: string;
  client?: WorkspaceHttpClient;
  focusedSessionId?: string | null;
  onOpenSession?: (sessionId: string) => void;
  gitUnavailableKind?: GitUnavailableKind | null;
  onGitUnavailableChange?: (kind: GitUnavailableKind | null) => void;
  onRetryGit?: () => void;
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

const CHECK_LABELS: Record<string, string> = {
  SUCCESS: 'Passed',
  FAILURE: 'Failed',
  ERROR: 'Failed',
  STARTUP_FAILURE: 'Failed',
  IN_PROGRESS: 'Running',
  PENDING: 'Running',
  QUEUED: 'Queued',
  WAITING: 'Queued',
  SKIPPED: 'Skipped',
  CANCELLED: 'Cancelled',
  NEUTRAL: 'Neutral',
  TIMED_OUT: 'Timed out',
  ACTION_REQUIRED: 'Action required',
  STALE: 'Stale',
};

/** Formats a raw GitHub check conclusion/state into a readable label. */
export function formatCheckStatusLabel(check: Pick<PrCheck, 'state' | 'conclusion'>): string {
  const raw = (check.conclusion ?? check.state).trim();
  if (!raw) return 'Pending';
  const mapped = CHECK_LABELS[raw.toUpperCase()];
  if (mapped) return mapped;
  const words = raw.replace(/_/g, ' ').toLowerCase();
  return words.charAt(0).toUpperCase() + words.slice(1);
}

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
    return <CheckCircle2 size={14} className="shrink-0 text-success" aria-hidden />;
  }
  if (outcome === 'fail') {
    return <XCircle size={14} className="shrink-0 text-danger" aria-hidden />;
  }
  return <Clock size={14} className="shrink-0 text-warn" aria-hidden />;
}

/** Loads PR info and checks with a stale-response / unmount guard. */
export async function loadChecksWithGuard(
  client: WorkspaceHttpClient,
  workspaceId: string,
  guard: LatestRequestGuard,
  apply: {
    setLoading: (v: boolean) => void;
    setError: (v: string | null) => void;
    setErrorCode?: (v: string | null) => void;
    setPr: (v: PrInfo | null) => void;
    setChecks: (v: PrCheck[]) => void;
  },
): Promise<void> {
  const reqId = guard.next();
  apply.setLoading(true);
  apply.setError(null);
  apply.setErrorCode?.(null);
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
    const normalized = toGitReviewError(err);
    apply.setError(normalized.message);
    apply.setErrorCode?.(normalized.code ?? null);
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
  gitUnavailableKind = null,
  onGitUnavailableChange,
  onRetryGit,
  initialSnapshot,
}: ChecksTabProps) {
  const [pr, setPr] = useState<PrInfo | null>(initialSnapshot?.pr ?? null);
  const [checks, setChecks] = useState<PrCheck[]>(initialSnapshot?.checks ?? []);
  const [loading, setLoading] = useState<boolean>(
    initialSnapshot?.loading ??
      (initialSnapshot?.pr === undefined &&
        initialSnapshot?.checks === undefined &&
        !initialSnapshot?.error &&
        !initialSnapshot?.errorCode),
  );
  const [error, setError] = useState<string | null>(initialSnapshot?.error ?? null);
  const [errorCode, setErrorCode] = useState<string | null>(initialSnapshot?.errorCode ?? null);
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
      setErrorCode,
      setPr,
      setChecks,
    });
  }, [client, workspaceId]);

  const localUnavailableKind = !pr ? toGitUnavailableKind(errorCode ?? undefined) : null;
  const effectiveUnavailableKind = gitUnavailableKind ?? localUnavailableKind;

  useEffect(() => {
    if (localUnavailableKind) {
      onGitUnavailableChange?.(localUnavailableKind);
    }
  }, [localUnavailableKind, onGitUnavailableChange]);

  useEffect(() => {
    if (
      initialSnapshot?.pr !== undefined ||
      initialSnapshot?.checks !== undefined ||
      initialSnapshot?.error ||
      initialSnapshot?.errorCode
    ) {
      return;
    }
    void refresh();
  }, [
    refresh,
    initialSnapshot?.pr,
    initialSnapshot?.checks,
    initialSnapshot?.error,
    initialSnapshot?.errorCode,
  ]);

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

  if (effectiveUnavailableKind) {
    return (
      <div data-testid="checks-tab" className="flex min-h-0 flex-1 flex-col">
        <GitUnavailableState
          kind={effectiveUnavailableKind}
          onRetry={onRetryGit ?? (() => void refresh())}
          retrying={loading}
        />
      </div>
    );
  }

  if (loading && !pr && checks.length === 0) {
    return (
      <div className="flex items-center gap-2 px-3 py-6 text-[12px] text-muted">
        <Loader2 size={14} className="animate-spin text-faint" aria-hidden />
        <span>Loading PR checks…</span>
      </div>
    );
  }

  if (error) {
    return (
      <div role="alert" data-testid="checks-error" className="px-4 py-6 text-center text-[12px] text-danger">
        <p className="mx-auto max-w-[280px]">{error}</p>
        <button
          type="button"
          onClick={() => void refresh()}
          className="mt-3 inline-flex min-h-[44px] items-center rounded-lg border border-border/70 bg-surface px-3 text-[12px] font-medium text-fg transition-colors hover:bg-fg/[0.05] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/35 sm:min-h-[28px]"
        >
          Retry
        </button>
      </div>
    );
  }

  if (!pr) {
    return (
      <div data-testid="checks-empty" className="px-4 py-10 text-center text-[12px] text-faint">
        No pull request for this branch.
      </div>
    );
  }

  return (
    <div data-testid="checks-tab" className="flex min-h-0 flex-1 flex-col">
      {/* PR summary */}
      <div className="flex shrink-0 items-center justify-between gap-2 border-b border-border/60 px-3 py-2">
        <div className="min-w-0">
          <div className="flex items-center gap-2 text-[12px]">
            <a
              href={pr.url}
              target="_blank"
              rel="noopener noreferrer"
              className="inline-flex items-center gap-1 font-medium text-fg hover:underline"
            >
              <span>PR #{pr.number}</span>
              <ExternalLink size={11} aria-hidden />
            </a>
            <span className="rounded bg-fg/[0.06] px-1.5 py-0.5 text-[10px] font-medium uppercase text-muted">
              {pr.state}
            </span>
          </div>
          <p className="mt-0.5 truncate text-[11px] text-faint">
            {pr.checks_summary}
          </p>
        </div>

        <button
          type="button"
          disabled={loading}
          onClick={() => void refresh()}
          title="Refresh checks"
          aria-label="Refresh checks"
          className="inline-flex h-11 w-11 shrink-0 items-center justify-center rounded-md text-faint transition-colors hover:bg-fg/[0.07] hover:text-fg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/35 disabled:opacity-40 sm:h-6 sm:w-6"
        >
          <RefreshCw size={12} className={loading ? 'animate-spin' : undefined} aria-hidden />
        </button>
      </div>

      {/* Check list */}
      <div className="scroll-thin min-h-0 flex-1 overflow-y-auto">
        {checks.length === 0 ? (
          <div className="px-4 py-8 text-center text-[12px] text-faint">
            No checks reported yet.
          </div>
        ) : (
          <ul className="divide-y divide-fg/[0.04]">
            {checks.map((check) => {
              const outcome = classifyCheckOutcome(check);
              const label = formatCheckStatusLabel(check);
              return (
                <li
                  key={check.name}
                  className="flex min-h-[44px] items-center justify-between gap-2 px-3 py-2 text-[12px] transition-colors hover:bg-fg/[0.04] sm:min-h-0"
                >
                  <div className="flex min-w-0 items-center gap-2">
                    <CheckStatusIcon outcome={outcome} />
                    <span className="truncate font-medium text-fg">
                      {check.name}
                    </span>
                  </div>
                  <div className="flex shrink-0 items-center gap-2">
                    <span className="text-[11px] text-faint">
                      {label}
                    </span>
                    {check.url ? (
                      <a
                        href={check.url}
                        target="_blank"
                        rel="noopener noreferrer"
                        aria-label={`Open ${check.name} details`}
                        className="inline-flex h-11 w-11 items-center justify-center rounded-md text-faint transition-colors hover:bg-fg/[0.07] hover:text-fg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/35 sm:h-6 sm:w-6"
                      >
                        <ExternalLink size={12} aria-hidden />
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
        <div className="shrink-0 border-t border-border/60 bg-panel p-2.5">
          {fixError ? (
            <div
              role="alert"
              data-testid="checks-fix-error"
              className="mb-2 rounded-md border border-danger/30 bg-danger/10 px-2.5 py-1.5 text-[12px] text-danger"
            >
              {fixError}
            </div>
          ) : null}
          <button
            type="button"
            disabled={fixing}
            onClick={() => void handleFixWithAgent()}
            className="inline-flex min-h-[44px] w-full items-center justify-center gap-1.5 rounded-lg bg-accent px-3 text-[12px] font-medium text-accent-fg transition-colors hover:bg-accent/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40 disabled:cursor-not-allowed disabled:opacity-40 sm:min-h-[32px]"
          >
            <Sparkles size={13} aria-hidden />
            <span>{fixing ? 'Starting agent…' : 'Fix with agent'}</span>
          </button>
        </div>
      ) : null}
    </div>
  );
}
