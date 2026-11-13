// List overview: summary stats, per-row status text, grouping, and the
// "How automations work" disclosure default.

import type { Automation, RunStatus } from '../../api/automationTypes';
import { relativeTime } from '../format';
import { formatNextRun, formatRunDateTime, relativeUntil } from './nextRun';

const DAY_MS = 86_400_000;

/** Lifecycle of an automation as the list shows it. */
export type AutomationPhase = 'active' | 'paused' | 'completed';

/** A one-time automation that already ran and is now off. */
export function isCompletedOnce(automation: Automation): boolean {
  return automation.schedule.type === 'once' && !automation.enabled && !automation.next_run_at && !!automation.last_run;
}

export function automationPhase(automation: Automation): AutomationPhase {
  if (automation.enabled) return 'active';
  return isCompletedOnce(automation) ? 'completed' : 'paused';
}

export interface AutomationStats {
  active: number;
  paused: number;
  completed: number;
  /** Soonest upcoming run among enabled automations. */
  nextRunAt: string | null;
  /** Automations whose latest run failed within the last 24 hours. */
  failedRecently: number;
}

export function automationStats(list: Automation[], now = Date.now()): AutomationStats {
  const stats: AutomationStats = { active: 0, paused: 0, completed: 0, nextRunAt: null, failedRecently: 0 };
  let soonest = Infinity;
  for (const a of list) {
    stats[automationPhase(a)] += 1;
    if (a.enabled && a.next_run_at) {
      const at = Date.parse(a.next_run_at);
      if (!Number.isNaN(at) && at < soonest) {
        soonest = at;
        stats.nextRunAt = a.next_run_at;
      }
    }
    const last = a.last_run;
    if (last?.status === 'failed') {
      const at = Date.parse(last.finished_at ?? last.started_at);
      if (!Number.isNaN(at) && now - at <= DAY_MS) stats.failedRecently += 1;
    }
  }
  return stats;
}

export interface StatChip {
  key: string;
  /** Emphasized part ("2", "in 25 min"). */
  value: string;
  label: string;
  /** Whether the value comes before the label. */
  valueFirst: boolean;
  tone: 'default' | 'danger';
}

/** Stats chips, in display order; the completed chip only when non-zero. */
export function statChips(stats: AutomationStats, now = Date.now()): StatChip[] {
  const chip = (key: string, value: string, label: string, valueFirst = true, tone: StatChip['tone'] = 'default'): StatChip => ({ key, value, label, valueFirst, tone });
  const chips = [chip('active', `${stats.active}`, 'active'), chip('paused', `${stats.paused}`, 'paused')];
  if (stats.completed) chips.push(chip('completed', `${stats.completed}`, 'completed'));
  if (stats.nextRunAt) chips.push(chip('next', relativeUntil(stats.nextRunAt, now), 'Next run', false));
  chips.push(chip('failed', `${stats.failedRecently}`, 'failed in last 24h', true, stats.failedRecently ? 'danger' : 'default'));
  return chips;
}

/** Third row line: when it runs next, or why it does not. */
export function scheduleStatusText(automation: Automation, now = Date.now(), timeZone?: string): string {
  const phase = automationPhase(automation);
  if (phase === 'completed') return `Completed · ran ${formatRunDateTime(automation.last_run!.started_at, timeZone)}`;
  if (phase === 'paused') return 'Paused · turn on to resume';
  if (!automation.next_run_at) return 'No upcoming runs';
  const next = formatNextRun(automation.next_run_at, now, timeZone);
  const [relative, absolute] = next.split(' · ');
  return absolute ? `Next run: ${relative} (${absolute})` : `Next run: ${next}`;
}

const RUN_LABEL: Record<RunStatus, string> = { succeeded: 'Succeeded', failed: 'Failed', running: 'Running', skipped: 'Skipped' };

/** "Last run 2h ago · Succeeded", or null before the first run. */
export function lastRunText(automation: Automation, now = Date.now()): string | null {
  const run = automation.last_run;
  if (!run) return null;
  const label = RUN_LABEL[run.status] ?? run.status;
  if (run.status === 'running') return `Running · started ${relativeTime(run.started_at, now)}`;
  return `Last run ${relativeTime(run.started_at, now)} · ${label}`;
}

export interface AutomationGroup {
  phase: AutomationPhase;
  title: string;
  items: Automation[];
}

const GROUP_TITLES: Record<AutomationPhase, string> = { active: 'Active', paused: 'Paused', completed: 'Completed' };

/** Active, then paused, then completed one-time runs; empty groups omitted. */
export function groupAutomations(list: Automation[]): AutomationGroup[] {
  const groups: AutomationGroup[] = (['active', 'paused', 'completed'] as const).map((phase) => ({ phase, title: GROUP_TITLES[phase], items: [] }));
  for (const a of list) groups.find((g) => g.phase === automationPhase(a))!.items.push(a);
  return groups.filter((g) => g.items.length > 0);
}

/**
 * Whether "How automations work" is expanded: always in the empty state;
 * otherwise collapsed unless the viewer opened it.
 */
export function introExpanded(count: number, userChoice: boolean | null): boolean {
  if (count === 0) return true;
  return userChoice ?? false;
}
