import { clsx } from 'clsx';
import { ExternalLink, Pencil, Play, RefreshCw } from 'lucide-react';
import { useCallback, useEffect, useState, type ReactNode } from 'react';
import type { Automation, AutomationRun, RunTrigger } from '../../api/automationTypes';
import type { ApiClient } from '../../api/http';
import type { MahcodeSocket } from '../../api/ws';
import { automationErrorMessage } from '../../lib/automations/errors';
import { automationEventOf } from '../../lib/automations/listState';
import { formatRunDateTime, relativeUntil, runDuration } from '../../lib/automations/nextRun';
import { scheduleStatusText } from '../../lib/automations/overview';
import { formatTtl } from '../../lib/automations/ttl';
import { Button, Spinner } from '../ui/primitives';
import { Switch } from '../ui/Switch';
import { useNow } from './AutomationList';
import { PAGE_COLUMN, ProjectChip, RunStatusPill } from './parts';

const TRIGGER: Record<RunTrigger, string> = { schedule: 'Scheduled', manual: 'Manual', catch_up: 'Catch-up' };
const RUNNING_POLL_MS = 10_000;

/** Recent runs, refreshed on `automation_run` events and while one is running. */
function useRuns(api: ApiClient, socket: MahcodeSocket, id: string, reloadKey: unknown) {
  const [runs, setRuns] = useState<AutomationRun[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const load = useCallback(() => {
    api
      .listAutomationRuns(id, 20)
      .then((list) => {
        setRuns(list);
        setError(null);
      })
      .catch((e: unknown) => setError(automationErrorMessage(e)));
  }, [api, id]);

  useEffect(load, [load, reloadKey]);
  useEffect(
    () =>
      socket.onMessage((message) => {
        const event = automationEventOf(message);
        if (event && (event.automationId === id || event.automationId === null)) load();
      }),
    [socket, id, load],
  );
  const running = runs?.some((run) => run.status === 'running') ?? false;
  useEffect(() => {
    if (!running) return;
    const timer = setInterval(load, RUNNING_POLL_MS);
    return () => clearInterval(timer);
  }, [running, load]);
  return { runs, error, reload: load };
}

export function AutomationDetail({
  api,
  socket,
  automation,
  onEdit,
  onRun,
  onToggle,
  onOpenSession,
}: {
  api: ApiClient;
  socket: MahcodeSocket;
  automation: Automation;
  onEdit: () => void;
  onRun: () => Promise<unknown>;
  onToggle: (enabled: boolean) => void;
  onOpenSession: (id: string) => void;
}) {
  const now = useNow();
  const [running, setRunning] = useState(false);
  const { runs, error, reload } = useRuns(api, socket, automation.id, automation.last_run?.id);

  const runNow = async () => {
    setRunning(true);
    try {
      await onRun();
    } finally {
      setRunning(false);
      reload();
    }
  };

  return (
    <div className={clsx(PAGE_COLUMN, 'space-y-5')}>
      <section className="rounded-xl border border-border bg-surface">
        <div className="flex flex-wrap items-center gap-2 border-b border-border px-4 py-3">
          <div className="flex min-w-0 flex-1 items-center gap-2">
            <Switch checked={automation.enabled} onChange={onToggle} label={automation.enabled ? 'Pause automation' : 'Enable automation'} />
            <span className="text-[13px] text-muted">{automation.enabled ? 'Enabled' : 'Paused'}</span>
          </div>
          <Button variant="secondary" className="min-h-[36px] px-3 can-hover:min-h-[32px]" onClick={onEdit}>
            <Pencil className="h-3.5 w-3.5" /> Edit
          </Button>
          <Button variant="primary" className="min-h-[36px] px-3 can-hover:min-h-[32px]" onClick={() => void runNow()} disabled={running}>
            {running ? <Spinner className="h-3.5 w-3.5" /> : <Play className="h-3.5 w-3.5" />} Run now
          </Button>
        </div>
        <dl className="grid grid-cols-1 gap-x-6 gap-y-3 px-4 py-4 text-[13px] sm:grid-cols-[140px_1fr]">
          <Row label="Project">
            <ProjectChip name={automation.project_name} />
          </Row>
          <Row label="Schedule">{automation.schedule_description}</Row>
          <Row label="Status">{scheduleStatusText(automation, now)}</Row>
          <Row label="Model">{automation.model ?? 'Default model'}</Row>
          {automation.agent && <Row label="Agent">{automation.agent}</Row>}
          <Row label="Auto-delete">
            {automation.session_ttl_seconds ? `Run sessions are deleted after ${formatTtl(automation.session_ttl_seconds)} without activity` : 'Off — run sessions are kept'}
          </Row>
          <Row label="Overlap">{automation.overlap === 'allow' ? 'Allow parallel runs' : 'Skip if the previous run is still running'}</Row>
          <Row label="After downtime">{automation.catch_up === 'run_once' ? 'Run once for missed times' : 'Skip missed runs'}</Row>
        </dl>
        <div className="border-t border-border px-4 py-3">
          <div className="mb-1.5 text-[12px] text-faint">Prompt</div>
          <pre className="scroll-thin max-h-60 overflow-auto whitespace-pre-wrap break-words font-mono text-[12.5px] leading-relaxed text-fg/90">
            {automation.prompt}
          </pre>
        </div>
      </section>

      <section aria-labelledby="runs-heading">
        <div className="mb-2 flex items-center justify-between px-1">
          <h2 id="runs-heading" className="text-[13px] font-medium text-muted">
            Recent runs
          </h2>
          <button
            type="button"
            onClick={reload}
            aria-label="Refresh runs"
            title="Refresh runs"
            className="inline-flex h-9 w-9 items-center justify-center rounded-md text-faint hover:bg-raised hover:text-fg can-hover:h-7 can-hover:w-7"
          >
            <RefreshCw className="h-3.5 w-3.5" />
          </button>
        </div>
        {error && <p className="mb-2 rounded-lg border border-danger/30 bg-danger/5 px-3 py-2 text-[13px] text-danger">{error}</p>}
        {runs === null && !error ? (
          <div className="flex justify-center py-8 text-muted">
            <Spinner />
          </div>
        ) : runs && runs.length === 0 ? (
          <p className="rounded-xl border border-dashed border-border px-4 py-8 text-center text-[13px] text-muted">
            No runs yet. Use Run now to try it.
          </p>
        ) : (
          <ul className="divide-y divide-border overflow-hidden rounded-xl border border-border bg-surface">
            {runs?.map((run) => <RunRow key={run.id} run={run} now={now} onOpenSession={onOpenSession} />)}
          </ul>
        )}
      </section>
    </div>
  );
}

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <>
      <dt className="text-faint sm:pt-0.5">{label}</dt>
      <dd className="-mt-2 min-w-0 text-fg/90 sm:mt-0">{children}</dd>
    </>
  );
}

function RunRow({ run, now, onOpenSession }: { run: AutomationRun; now: number; onOpenSession: (id: string) => void }) {
  const duration = runDuration(run.started_at, run.finished_at);
  return (
    <li className="flex flex-wrap items-center gap-x-3 gap-y-1 px-4 py-2.5 text-[13px]">
      <RunStatusPill run={run} />
      <span className="text-muted">{TRIGGER[run.trigger] ?? run.trigger}</span>
      <span className="tabular-nums text-fg/90" title={run.started_at}>
        {formatRunDateTime(run.started_at)}
        <span className="ml-1.5 text-faint">({relativeUntil(run.started_at, now)})</span>
      </span>
      {duration && <span className="tabular-nums text-faint">{duration}</span>}
      <span className="ml-auto">
        {run.session_id ? (
          <button
            type="button"
            onClick={() => onOpenSession(run.session_id!)}
            className="inline-flex min-h-[36px] items-center gap-1 rounded-md px-2 text-[13px] text-accent hover:bg-accent/10 can-hover:min-h-[28px]"
          >
            Open session <ExternalLink className="h-3.5 w-3.5" aria-hidden />
          </button>
        ) : (
          <span className="text-[12px] text-faint">No session</span>
        )}
      </span>
      {run.error && <p className="basis-full text-[12px] text-danger">{run.error}</p>}
    </li>
  );
}
