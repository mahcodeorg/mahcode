import { clsx } from 'clsx';
import { CalendarClock, Loader2, Pencil, Play, Plus, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import type { Automation, Schedule } from '../../../api/automationTypes';
import type { ApiClient } from '../../../api/http';
import { BotScheduleModal } from './BotScheduleModal';

export interface BotSchedulesCardProps {
  api: ApiClient;
  botId: string;
  projectId: string;
  /** Optional preloaded schedules (primarily for tests / instant render). */
  initialSchedules?: readonly Automation[];
}

function formatDateTime(ts: string | null | undefined): string {
  if (!ts) return 'unscheduled';
  const date = new Date(ts);
  if (Number.isNaN(date.getTime())) return ts;
  return date.toLocaleString(undefined, { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' });
}

/** Exact technical summary pill for a schedule (cron + tz, interval + anchor, or once). */
export function formatScheduleDetail(schedule: Schedule): string {
  if (schedule.type === 'cron') {
    return schedule.timezone ? `${schedule.expr} · ${schedule.timezone}` : schedule.expr;
  }
  if (schedule.type === 'once') {
    return `at ${formatDateTime(schedule.at)}`;
  }
  const s = schedule.every_seconds;
  let span: string;
  if (s % 86_400 === 0) span = `every ${s / 86_400}d`;
  else if (s % 3600 === 0) span = `every ${s / 3600}h`;
  else span = `every ${Math.round(s / 60)}m`;
  return schedule.start_at ? `${span} · anchor ${schedule.start_at}` : span;
}

/** Bot-scoped auto-ping schedules card backed by `/api/automations?target_bot_id=...`. */
export function BotSchedulesCard({ api, botId, projectId, initialSchedules }: BotSchedulesCardProps) {
  const [schedules, setSchedules] = useState<Automation[]>(() => (initialSchedules ? [...initialSchedules] : []));
  const [loading, setLoading] = useState(initialSchedules == null);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [modalOpen, setModalOpen] = useState(false);
  const [editing, setEditing] = useState<Automation | null>(null);

  const load = useCallback(async () => {
    try {
      const list = await api.listAutomations(undefined, botId);
      setSchedules(list.filter((a) => a.target_bot_id === botId));
      setError(null);
    } catch (err) {
      setError((err as Error).message || 'Could not load schedules');
    } finally {
      setLoading(false);
    }
  }, [api, botId]);

  useEffect(() => {
    if (initialSchedules != null) return;
    let active = true;
    setLoading(true);
    void (async () => {
      try {
        const list = await api.listAutomations(undefined, botId);
        if (!active) return;
        setSchedules(list.filter((a) => a.target_bot_id === botId));
        setError(null);
      } catch (err) {
        if (!active) return;
        setError((err as Error).message || 'Could not load schedules');
      } finally {
        if (active) setLoading(false);
      }
    })();
    return () => {
      active = false;
    };
  }, [api, botId, initialSchedules]);

  const openCreate = () => {
    setEditing(null);
    setModalOpen(true);
  };

  const openEdit = (auto: Automation) => {
    setEditing(auto);
    setModalOpen(true);
  };

  const handleSaved = (saved: Automation, isEdit: boolean) => {
    setSchedules((prev) => (isEdit ? prev.map((a) => (a.id === saved.id ? saved : a)) : [...prev, saved]));
    setError(null);
  };

  const toggleEnabled = async (auto: Automation) => {
    setBusyId(auto.id);
    try {
      const updated = await api.updateAutomation(auto.id, { enabled: !auto.enabled });
      setSchedules((prev) => prev.map((a) => (a.id === updated.id ? updated : a)));
      setError(null);
    } catch (err) {
      setError((err as Error).message || 'Could not update schedule');
    } finally {
      setBusyId(null);
    }
  };

  const runNow = async (auto: Automation) => {
    setBusyId(auto.id);
    try {
      await api.runAutomation(auto.id);
      await load();
    } catch (err) {
      setError((err as Error).message || 'Could not trigger schedule');
    } finally {
      setBusyId(null);
    }
  };

  const remove = async (auto: Automation) => {
    setBusyId(auto.id);
    try {
      await api.deleteAutomation(auto.id);
      setSchedules((prev) => prev.filter((a) => a.id !== auto.id));
      setError(null);
    } catch (err) {
      setError((err as Error).message || 'Could not delete schedule');
    } finally {
      setBusyId(null);
    }
  };

  return (
    <section aria-label="Bot schedules" className="px-2 py-1">
      <div className="mb-1.5 flex items-center justify-between gap-2 px-0.5">
        <div className="flex items-center gap-2 text-[11px] font-semibold uppercase tracking-wider text-faint">
          <CalendarClock className="h-3.5 w-3.5 text-muted" aria-hidden />
          <span>Schedules</span>
          <span className="rounded-full bg-fg/10 px-1.5 text-[11px] font-medium leading-[18px] text-muted tabular-nums">
            {schedules.length}
          </span>
        </div>
        <button
          type="button"
          onClick={openCreate}
          className="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-md px-1.5 py-0.5 text-[11px] font-medium text-accent transition-colors hover:bg-fg/[0.05] focus-visible:bg-fg/[0.07] focus-visible:outline-none"
        >
          <Plus className="h-3 w-3" aria-hidden />
          Add schedule
        </button>
      </div>

      {error ? (
        <p role="alert" className="mb-2 rounded-md bg-danger/10 px-2 py-1 text-[11px] text-danger">
          {error}
        </p>
      ) : null}

      {loading ? (
        <p className="px-0.5 py-1 text-[12px] text-faint">Loading schedules…</p>
      ) : schedules.length === 0 ? (
        <p className="px-0.5 py-1 text-[12px] text-faint">No auto-ping schedules yet.</p>
      ) : (
        <ul className="space-y-1.5" aria-label="Schedule list">
          {schedules.map((auto) => {
            const busy = busyId === auto.id;
            const lastStatus = auto.last_run?.status;
            const detail = formatScheduleDetail(auto.schedule);
            return (
              <li
                key={auto.id}
                className="rounded-lg bg-fg/[0.025] p-2 ring-1 ring-fg/[0.06] transition-colors hover:bg-fg/[0.04]"
              >
                <div className="flex items-center gap-1.5">
                  <button
                    type="button"
                    role="switch"
                    aria-checked={auto.enabled}
                    aria-label={`Toggle ${auto.name}`}
                    disabled={busy}
                    onClick={() => void toggleEnabled(auto)}
                    className={clsx(
                      'h-3.5 w-6 shrink-0 rounded-full transition-colors',
                      auto.enabled ? 'bg-accent' : 'bg-fg/20',
                    )}
                  >
                    <span
                      className={clsx(
                        'block h-2.5 w-2.5 rounded-full bg-white transition-transform',
                        auto.enabled ? 'translate-x-3' : 'translate-x-0.5',
                      )}
                    />
                  </button>
                  <span className="min-w-0 flex-1 truncate text-[12.5px] font-semibold text-fg">
                    {auto.name}
                  </span>
                  <button
                    type="button"
                    title="Edit schedule"
                    aria-label={`Edit ${auto.name}`}
                    disabled={busy}
                    onClick={() => openEdit(auto)}
                    className="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded text-faint transition-colors hover:bg-fg/[0.07] hover:text-fg disabled:opacity-40"
                  >
                    <Pencil className="h-3 w-3" aria-hidden />
                  </button>
                  <button
                    type="button"
                    title="Run now"
                    aria-label={`Run ${auto.name} now`}
                    disabled={busy}
                    onClick={() => void runNow(auto)}
                    className="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded text-faint transition-colors hover:bg-fg/[0.07] hover:text-fg disabled:opacity-40"
                  >
                    {busy ? <Loader2 className="h-3 w-3 animate-spin" aria-hidden /> : <Play className="h-3 w-3" aria-hidden />}
                  </button>
                  <button
                    type="button"
                    title="Delete schedule"
                    aria-label={`Delete ${auto.name}`}
                    disabled={busy}
                    onClick={() => void remove(auto)}
                    className="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded text-faint transition-colors hover:bg-danger/10 hover:text-danger disabled:opacity-40"
                  >
                    <Trash2 className="h-3 w-3" aria-hidden />
                  </button>
                </div>

                <div className="mt-1.5 space-y-1 pl-7">
                  <div className="flex flex-wrap items-center gap-x-1.5 gap-y-0.5 text-[11px] text-muted">
                    <span className="font-medium text-fg/85">{auto.schedule_description}</span>
                  </div>
                  <div className="font-mono text-[10.5px] leading-snug text-faint break-all">
                    {detail}
                  </div>
                  <div className="flex flex-wrap items-center gap-x-1.5 gap-y-0.5 text-[11px] text-faint">
                    <span>next {formatDateTime(auto.next_run_at)}</span>
                    {lastStatus ? (
                      <span
                        className={clsx(
                          'rounded-full px-1.5 py-0 text-[10px] font-medium leading-[16px]',
                          lastStatus === 'succeeded' && 'bg-success/12 text-success',
                          lastStatus === 'failed' && 'bg-danger/12 text-danger',
                          lastStatus === 'running' && 'bg-accent/12 text-accent',
                          lastStatus === 'skipped' && 'bg-fg/10 text-muted',
                        )}
                      >
                        last {lastStatus}
                      </span>
                    ) : null}
                  </div>
                </div>

                {auto.prompt ? (
                  <button
                    type="button"
                    onClick={() => openEdit(auto)}
                    title="Click to view and edit full prompt"
                    className="mt-1.5 block w-full rounded-md bg-fg/[0.03] px-2 py-1 text-left text-[11px] leading-snug text-muted transition-colors hover:bg-fg/[0.06] hover:text-fg/90 focus-visible:bg-fg/[0.06] focus-visible:outline-none"
                  >
                    <span className="line-clamp-2">{auto.prompt}</span>
                  </button>
                ) : null}
              </li>
            );
          })}
        </ul>
      )}

      <BotScheduleModal
        open={modalOpen}
        api={api}
        botId={botId}
        projectId={projectId}
        editing={editing}
        onSaved={handleSaved}
        onClose={() => setModalOpen(false)}
      />
    </section>
  );
}
