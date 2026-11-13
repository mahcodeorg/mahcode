import { clsx } from 'clsx';
import { CalendarClock, Plus, RefreshCw } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import type { Automation, RunStatus } from '../../api/automationTypes';
import { automationPhase, groupAutomations, lastRunText, scheduleStatusText, type AutomationPhase } from '../../lib/automations/overview';
import { automationProjects, type AutomationsState } from '../../lib/automations/listState';
import { Button, Spinner } from '../ui/primitives';
import { Chip } from '../ui/Segmented';
import { Switch } from '../ui/Switch';
import { ListIntro, StatsRow } from './ListIntro';
import { AutomationMenuButton, PAGE_COLUMN, ProjectChip, runStatusLabel, UnsupportedNotice, type AutomationActions } from './parts';

/** Re-render every 30s so "in 25 min" stays current. */
export function useNow(intervalMs = 30_000): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), intervalMs);
    return () => clearInterval(timer);
  }, [intervalMs]);
  return now;
}

export function AutomationList({
  state,
  actions,
  onOpen,
  onNew,
  onToggle,
  onOpenSession,
  onRetry,
}: {
  state: AutomationsState;
  actions: AutomationActions;
  onOpen: (automation: Automation) => void;
  onNew: () => void;
  onToggle: (automation: Automation, enabled: boolean) => void;
  onOpenSession: (id: string) => void;
  onRetry: () => void;
}) {
  const now = useNow();
  const [project, setProject] = useState<string | null>(null);
  const projects = useMemo(() => automationProjects(state.automations), [state.automations]);
  const shown = project ? state.automations.filter((a) => a.project_id === project) : state.automations;

  if (state.status === 'unsupported') return <UnsupportedNotice />;
  if (state.status === 'loading') {
    return (
      <div className="flex flex-1 justify-center py-16 text-muted">
        <Spinner className="h-5 w-5" />
      </div>
    );
  }
  if (state.status === 'error') {
    return (
      <div className="mx-auto mt-10 max-w-md rounded-lg border border-danger/30 bg-danger/5 p-4 text-sm text-danger">
        Could not load automations: {state.error}
        <button type="button" className="mt-2 flex items-center gap-1.5 underline" onClick={onRetry}>
          <RefreshCw className="h-3.5 w-3.5" /> Retry
        </button>
      </div>
    );
  }
  if (state.automations.length === 0) return <EmptyAutomations onNew={onNew} />;

  const groups = groupAutomations(shown);
  return (
    <div className={PAGE_COLUMN}>
      <ListIntro count={state.automations.length} />
      <div className="mt-5 flex flex-col gap-3">
        <StatsRow automations={state.automations} now={now} />
        {projects.length > 1 && (
          <div className="flex flex-wrap gap-1.5" role="radiogroup" aria-label="Filter by project">
            <Chip role="radio" selected={project === null} onClick={() => setProject(null)}>
              All projects
            </Chip>
            {projects.map((p) => (
              <Chip key={p.id} role="radio" selected={project === p.id} onClick={() => setProject(p.id)}>
                {p.name}
              </Chip>
            ))}
          </div>
        )}
      </div>
      <div className="mt-5 space-y-6">
        {groups.map((group) => (
          <section key={group.phase} aria-labelledby={`automations-${group.phase}`}>
            <h2 id={`automations-${group.phase}`} className="mb-2 flex items-center gap-2 px-1 text-[12px] font-medium uppercase tracking-wide text-faint">
              {group.title}
              <span className="tabular-nums">{group.items.length}</span>
            </h2>
            <ul className="divide-y divide-border overflow-hidden rounded-xl border border-border bg-surface" aria-label={`${group.title} automations`}>
              {group.items.map((automation) => (
                <AutomationRow
                  key={automation.id}
                  automation={automation}
                  now={now}
                  actions={actions}
                  onOpen={() => onOpen(automation)}
                  onToggle={(enabled) => onToggle(automation, enabled)}
                  onOpenSession={onOpenSession}
                />
              ))}
            </ul>
          </section>
        ))}
      </div>
    </div>
  );
}

const PHASE_PILL: Record<AutomationPhase, { label: string; className: string }> = {
  active: { label: 'Active', className: 'bg-accent/10 text-accent' },
  paused: { label: 'Paused', className: 'bg-raised text-muted' },
  completed: { label: 'Completed', className: 'bg-success/10 text-success' },
};

const RUN_DOT: Record<RunStatus, string> = {
  succeeded: 'bg-success',
  failed: 'bg-danger',
  running: 'bg-accent pulse-dot',
  skipped: 'bg-faint',
};

function AutomationRow({
  automation,
  now,
  actions,
  onOpen,
  onToggle,
  onOpenSession,
}: {
  automation: Automation;
  now: number;
  actions: AutomationActions;
  onOpen: () => void;
  onToggle: (enabled: boolean) => void;
  onOpenSession: (id: string) => void;
}) {
  const [menuOpen, setMenuOpen] = useState(false);
  const phase = automationPhase(automation);
  const pill = PHASE_PILL[phase];
  const run = automation.last_run;
  // A completed one-time run already says when it ran; keep only the outcome.
  const lastRun = run && phase === 'completed' ? runStatusLabel(run.status) : lastRunText(automation, now);
  return (
    <li className={clsx('relative flex items-start gap-3 px-3 py-3 transition-colors hover:bg-raised/50 sm:px-4', menuOpen && 'bg-raised/50')}>
      <span
        className={clsx(
          'mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-lg',
          phase === 'active' ? 'bg-accent/10 text-accent' : 'bg-raised text-faint',
        )}
        aria-hidden
      >
        <CalendarClock className="h-4 w-4" />
      </span>
      <div className="min-w-0 flex-1">
        <div className="flex min-w-0 items-center gap-2">
          {/* Stretched button: the whole row opens the details. */}
          <button
            type="button"
            onClick={onOpen}
            className="min-w-0 truncate text-left text-[14px] font-medium after:absolute after:inset-0 after:content-[''] focus-visible:outline-none focus-visible:after:rounded-sm focus-visible:after:ring-2 focus-visible:after:ring-inset focus-visible:after:ring-accent"
          >
            {automation.name}
          </button>
          <span className={clsx('inline-flex h-5 shrink-0 items-center rounded-full px-1.5 text-[11px] font-medium', pill.className)}>{pill.label}</span>
        </div>
        <div className="mt-1 flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-[12.5px] text-muted">
          <ProjectChip name={automation.project_name} />
          <span className="line-clamp-2 min-w-0 max-w-full break-words sm:line-clamp-1" title={automation.schedule_description}>
            {automation.schedule_description}
          </span>
        </div>
        <div className="mt-1.5 flex min-w-0 flex-wrap items-center gap-x-3 gap-y-0.5 text-[12px] text-faint">
          <span className={clsx('tabular-nums', phase === 'active' && 'text-muted')}>{scheduleStatusText(automation, now)}</span>
          {lastRun && run && (
            <LastRun text={lastRun} dot={RUN_DOT[run.status] ?? 'bg-faint'} error={run.error} sessionId={run.session_id} onOpenSession={onOpenSession} />
          )}
        </div>
      </div>
      <div className="relative z-10 flex shrink-0 items-center gap-0.5 self-center">
        <Switch checked={automation.enabled} onChange={onToggle} label="Enabled" />
        <AutomationMenuButton automation={automation} actions={actions} onOpenChange={setMenuOpen} />
      </div>
    </li>
  );
}

/** "● Last run 2h ago · Succeeded"; opens the run's session when it has one. */
function LastRun({
  text,
  dot,
  error,
  sessionId,
  onOpenSession,
}: {
  text: string;
  dot: string;
  error: string | null;
  sessionId: string | null;
  onOpenSession: (id: string) => void;
}) {
  const content = (
    <>
      <span className={clsx('h-1.5 w-1.5 shrink-0 rounded-full', dot)} aria-hidden />
      {text}
    </>
  );
  if (!sessionId) {
    return (
      <span className="inline-flex items-center gap-1.5" title={error ?? undefined}>
        {content}
      </span>
    );
  }
  return (
    <button
      type="button"
      onClick={() => onOpenSession(sessionId)}
      title={error ?? 'Open this run’s session'}
      className="relative z-10 inline-flex items-center gap-1.5 rounded hover:text-fg hover:underline"
    >
      {content}
    </button>
  );
}

function EmptyAutomations({ onNew }: { onNew: () => void }) {
  return (
    <div className={PAGE_COLUMN}>
      <ListIntro count={0} />
      <div className="mt-6 flex flex-col items-center gap-4 rounded-xl border border-dashed border-border px-5 py-8 text-center">
        <span className="flex h-11 w-11 items-center justify-center rounded-xl bg-accent/10 text-accent">
          <CalendarClock className="h-5 w-5" aria-hidden />
        </span>
        <div className="space-y-1">
          <p className="text-[15px] font-medium">No automations yet</p>
          <p className="text-[13px] text-muted">Create one to run a prompt on a schedule, for example:</p>
        </div>
        <div className="w-full max-w-md rounded-lg border border-border bg-surface p-3 text-left text-[13px]">
          <p className="font-medium">Morning triage · weekdays at 09:00</p>
          <p className="mt-1 font-mono text-[12px] text-muted">“Summarize new GitHub issues and failing CI runs since yesterday.”</p>
        </div>
        <Button variant="primary" className="min-h-[40px]" onClick={onNew}>
          <Plus className="h-4 w-4" /> New automation
        </Button>
      </div>
    </div>
  );
}
