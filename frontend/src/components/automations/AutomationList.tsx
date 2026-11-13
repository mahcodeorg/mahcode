import { clsx } from 'clsx';
import { CalendarClock, Plus, RefreshCw } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import type { Automation } from '../../api/automationTypes';
import { formatNextRun } from '../../lib/automations/nextRun';
import { automationProjects, type AutomationsState } from '../../lib/automations/listState';
import { Button, Spinner } from '../ui/primitives';
import { Chip } from '../ui/Segmented';
import { Switch } from '../ui/Switch';
import { AutomationMenuButton, ProjectChip, RunStatusPill, UnsupportedNotice, type AutomationActions } from './parts';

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

  return (
    <div className="mx-auto w-full max-w-3xl px-3 py-4 sm:px-6">
      {projects.length > 1 && (
        <div className="mb-3 flex flex-wrap gap-1.5" role="radiogroup" aria-label="Filter by project">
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
      <ul className="divide-y divide-border overflow-hidden rounded-xl border border-border bg-surface" aria-label="Automations">
        {shown.map((automation) => (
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
    </div>
  );
}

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
  const next = automation.enabled ? formatNextRun(automation.next_run_at, now) : 'Paused';
  return (
    <li className={clsx('group/row flex items-center gap-2 pr-2 transition-colors hover:bg-raised/50', menuOpen && 'bg-raised/50')}>
      <button type="button" onClick={onOpen} className="flex min-w-0 flex-1 items-start gap-3 py-3 pl-3 text-left sm:pl-4">
        <span
          className={clsx(
            'mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-lg',
            automation.enabled ? 'bg-accent/10 text-accent' : 'bg-raised text-faint',
          )}
          aria-hidden
        >
          <CalendarClock className="h-4 w-4" />
        </span>
        <span className="min-w-0 flex-1">
          <span className={clsx('block truncate text-[14px] font-medium', !automation.enabled && 'text-muted')}>{automation.name}</span>
          <span className="mt-0.5 flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-[12px] text-muted">
            <ProjectChip name={automation.project_name} />
            <span className="min-w-0 truncate">{automation.schedule_description}</span>
          </span>
          <span className="mt-1 block truncate text-[12px] text-faint">
            {automation.enabled ? <>Next {next}</> : next}
          </span>
          {automation.last_run && (
            <span className="mt-1.5 flex sm:hidden">
              <RunStatusPill run={automation.last_run} />
            </span>
          )}
        </span>
      </button>
      {automation.last_run && (
        <span className="hidden sm:inline-flex">
          <RunStatusPill run={automation.last_run} onOpenSession={onOpenSession} />
        </span>
      )}
      <Switch checked={automation.enabled} onChange={onToggle} label={automation.enabled ? `Pause ${automation.name}` : `Enable ${automation.name}`} />
      <AutomationMenuButton automation={automation} actions={actions} onOpenChange={setMenuOpen} />
    </li>
  );
}

function EmptyAutomations({ onNew }: { onNew: () => void }) {
  return (
    <div className="mx-auto flex max-w-lg flex-1 flex-col items-center justify-center gap-4 px-6 py-16 text-center">
      <span className="flex h-12 w-12 items-center justify-center rounded-xl bg-accent/10 text-accent">
        <CalendarClock className="h-6 w-6" aria-hidden />
      </span>
      <div className="space-y-2">
        <p className="text-[17px] font-medium">Run prompts on a schedule</p>
        <p className="text-sm text-muted">
          An automation sends a prompt to a project on a schedule. Each run starts a normal session you can open from the sidebar, and old run
          sessions can delete themselves.
        </p>
      </div>
      <div className="w-full rounded-xl border border-border bg-surface p-3 text-left text-[13px]">
        <div className="flex items-center gap-2 text-faint">
          <CalendarClock className="h-3.5 w-3.5" aria-hidden /> Example
        </div>
        <p className="mt-1.5 font-medium">Morning triage · weekdays at 09:00</p>
        <p className="mt-1 font-mono text-[12px] text-muted">“Summarize new GitHub issues and failing CI runs since yesterday.”</p>
      </div>
      <Button variant="primary" onClick={onNew}>
        <Plus className="h-4 w-4" /> New automation
      </Button>
    </div>
  );
}
