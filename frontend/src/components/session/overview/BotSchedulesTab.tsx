import { clsx } from 'clsx';
import { CalendarClock, Loader2, Pencil, Play, Plus, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import type { Automation, Schedule } from '../../../api/automationTypes';
import type { ApiClient } from '../../../api/http';
import { Notice, SectionHeader } from '../../settings/SettingsParts';
import { BotScheduleModal } from './BotScheduleModal';

export interface BotSchedulesTabProps {
  api: ApiClient;
  botId: string;
  projectId: string;
  onSchedulesChanged?: (count: number) => void;
  initialSchedules?: readonly Automation[];
  /** Increment to reload after changes made elsewhere. */
  refreshKey?: number;
}

const ISO_TIMESTAMP_RE = /\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(?::\d{2}(?:\.\d+)?)?(?:Z|[+-]\d{2}:\d{2})/g;

export function formatDateTime(ts: string | null | undefined): string {
  if (!ts) return 'unscheduled';
  const date = new Date(ts);
  if (Number.isNaN(date.getTime())) return ts;
  return date.toLocaleString(undefined, {
    month: 'short',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  });
}

/** Replaces raw ISO anchor strings inside human-readable schedule descriptions. */
export function formatScheduleDescription(description: string): string {
  return description.replace(ISO_TIMESTAMP_RE, (match) => formatDateTime(match));
}

/** Concise technical summary pill for a schedule (cron + tz, interval + start date, or once). */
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
  return schedule.start_at ? `${span} · starts ${formatDateTime(schedule.start_at)}` : span;
}

/** Full schedule management tab rendered inside `BotSettingsModal`. */
export function BotSchedulesTab({
  api,
  botId,
  projectId,
  onSchedulesChanged,
  initialSchedules,
  refreshKey = 0,
}: BotSchedulesTabProps) {
  const [schedules, setSchedules] = useState<Automation[]>(() =>
    initialSchedules ? [...initialSchedules] : [],
  );
  const [loading, setLoading] = useState(initialSchedules == null);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [modalOpen, setModalOpen] = useState(false);
  const [editing, setEditing] = useState<Automation | null>(null);
  const onSchedulesChangedRef = useRef(onSchedulesChanged);
  onSchedulesChangedRef.current = onSchedulesChanged;
  const reqSeqRef = useRef(0);

  useEffect(
    () => () => {
      reqSeqRef.current += 1;
    },
    [],
  );

  const load = useCallback(async () => {
    const seq = ++reqSeqRef.current;
    try {
      const list = await api.listAutomations(undefined, botId);
      if (seq !== reqSeqRef.current) return;
      const filtered = list.filter((a) => a.target_bot_id === botId);
      setSchedules(filtered);
      setError(null);
      onSchedulesChangedRef.current?.(filtered.length);
    } catch (err) {
      if (seq !== reqSeqRef.current) return;
      setError((err as Error).message || 'Could not load schedules');
    } finally {
      if (seq === reqSeqRef.current) setLoading(false);
    }
  }, [api, botId]);

  useEffect(() => {
    if (initialSchedules != null) return;
    const seq = ++reqSeqRef.current;
    setLoading(true);
    void (async () => {
      try {
        const list = await api.listAutomations(undefined, botId);
        if (seq !== reqSeqRef.current) return;
        const filtered = list.filter((a) => a.target_bot_id === botId);
        setSchedules(filtered);
        setError(null);
      } catch (err) {
        if (seq !== reqSeqRef.current) return;
        setError((err as Error).message || 'Could not load schedules');
      } finally {
        if (seq === reqSeqRef.current) setLoading(false);
      }
    })();
    return () => {
      reqSeqRef.current += 1;
    };
  }, [api, botId, initialSchedules]);

  // Silent reload: notifying the host would bump the key again.
  const seenKey = useRef(refreshKey);
  useEffect(() => {
    if (seenKey.current === refreshKey) return;
    seenKey.current = refreshKey;
    const seq = ++reqSeqRef.current;
    void (async () => {
      try {
        const list = await api.listAutomations(undefined, botId);
        if (seq !== reqSeqRef.current) return;
        const filtered = list.filter((a) => a.target_bot_id === botId);
        setSchedules(filtered);
        // Close the editor when its schedule is gone.
        if (editing && !filtered.some((a) => a.id === editing.id)) setModalOpen(false);
      } catch (err) {
        if (seq !== reqSeqRef.current) return;
        setError((err as Error).message || 'Could not load schedules');
      }
    })();
    return () => {
      reqSeqRef.current += 1;
    };
  }, [api, botId, refreshKey, editing]);

  const openCreate = () => {
    setEditing(null);
    setModalOpen(true);
  };

  const openEdit = (auto: Automation) => {
    setEditing(auto);
    setModalOpen(true);
  };

  const handleSaved = (saved: Automation, isEdit: boolean) => {
    setSchedules((prev) => {
      const next = isEdit ? prev.map((a) => (a.id === saved.id ? saved : a)) : [...prev, saved];
      onSchedulesChangedRef.current?.(next.length);
      return next;
    });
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
      setSchedules((prev) => {
        const next = prev.filter((a) => a.id !== auto.id);
        onSchedulesChangedRef.current?.(next.length);
        return next;
      });
      setError(null);
    } catch (err) {
      setError((err as Error).message || 'Could not delete schedule');
    } finally {
      setBusyId(null);
    }
  };

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <SectionHeader
          title="Schedules"
          description="Recurring prompts and one-off runs triggered automatically for this bot."
        />
        <button
          type="button"
          onClick={openCreate}
          className="inline-flex shrink-0 items-center gap-1.5 rounded-xl bg-accent px-3.5 py-2 text-[12.5px] font-medium text-accent-fg shadow-xs transition-opacity hover:opacity-90"
        >
          <Plus className="h-3.5 w-3.5" aria-hidden />
          Add schedule
        </button>
      </div>

      {error ? <Notice tone="danger">{error}</Notice> : null}

      {loading ? (
        <div className="flex items-center justify-center gap-2 rounded-2xl bg-fg/[0.028] px-6 py-10 text-[13px] text-muted ring-1 ring-fg/[0.06]">
          <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
          Loading schedules…
        </div>
      ) : schedules.length === 0 ? (
        <div className="flex flex-col items-center justify-center rounded-2xl bg-fg/[0.028] px-6 py-12 text-center ring-1 ring-fg/[0.06]">
          <span className="mb-3 flex h-11 w-11 items-center justify-center rounded-xl bg-emerald-500/15 text-emerald-600 ring-1 ring-emerald-500/25 dark:text-emerald-300">
            <CalendarClock className="h-5 w-5" aria-hidden />
          </span>
          <h3 className="text-[14px] font-semibold text-fg">No schedules yet</h3>
          <p className="mt-1 max-w-sm text-[12.5px] leading-relaxed text-muted">
            Automatically prompt this bot on a recurring interval, cron schedule, or one-time date.
          </p>
          <button
            type="button"
            onClick={openCreate}
            className="mt-4 inline-flex items-center gap-1.5 rounded-xl bg-fg/[0.06] px-3.5 py-2 text-[12.5px] font-medium text-fg ring-1 ring-fg/[0.08] transition-colors hover:bg-fg/[0.1]"
          >
            <Plus className="h-3.5 w-3.5" aria-hidden />
            Add schedule
          </button>
        </div>
      ) : (
        <ul className="space-y-3" aria-label="Schedule list">
          {schedules.map((auto) => {
            const busy = busyId === auto.id;
            const lastStatus = auto.last_run?.status;
            const detail = formatScheduleDetail(auto.schedule);
            const description = formatScheduleDescription(auto.schedule_description);
            return (
              <li
                key={auto.id}
                className="rounded-2xl bg-fg/[0.03] p-4 ring-1 ring-fg/[0.06] transition-colors hover:bg-fg/[0.045]"
              >
                <div className="flex items-center gap-2.5">
                  <button
                    type="button"
                    role="switch"
                    aria-checked={auto.enabled}
                    aria-label={`Toggle ${auto.name}`}
                    disabled={busy}
                    onClick={() => void toggleEnabled(auto)}
                    className={clsx(
                      'h-4 w-7 shrink-0 rounded-full transition-colors disabled:opacity-50',
                      auto.enabled ? 'bg-accent' : 'bg-fg/20',
                    )}
                  >
                    <span
                      className={clsx(
                        'block h-3 w-3 rounded-full bg-white shadow-xs transition-transform',
                        auto.enabled ? 'translate-x-3.5' : 'translate-x-0.5',
                      )}
                    />
                  </button>
                  <span className="min-w-0 flex-1 truncate text-[13.5px] font-semibold text-fg">
                    {auto.name}
                  </span>
                  <div className="flex shrink-0 items-center gap-1">
                    <button
                      type="button"
                      title="Edit schedule"
                      aria-label={`Edit ${auto.name}`}
                      disabled={busy}
                      onClick={() => openEdit(auto)}
                      className="inline-flex h-7 w-7 items-center justify-center rounded-lg text-faint transition-colors hover:bg-fg/[0.07] hover:text-fg disabled:opacity-40"
                    >
                      <Pencil className="h-3.5 w-3.5" aria-hidden />
                    </button>
                    <button
                      type="button"
                      title="Run now"
                      aria-label={`Run ${auto.name} now`}
                      disabled={busy}
                      onClick={() => void runNow(auto)}
                      className="inline-flex h-7 w-7 items-center justify-center rounded-lg text-faint transition-colors hover:bg-fg/[0.07] hover:text-fg disabled:opacity-40"
                    >
                      {busy ? (
                        <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />
                      ) : (
                        <Play className="h-3.5 w-3.5" aria-hidden />
                      )}
                    </button>
                    <button
                      type="button"
                      title="Delete schedule"
                      aria-label={`Delete ${auto.name}`}
                      disabled={busy}
                      onClick={() => void remove(auto)}
                      className="inline-flex h-7 w-7 items-center justify-center rounded-lg text-faint transition-colors hover:bg-danger/10 hover:text-danger disabled:opacity-40"
                    >
                      <Trash2 className="h-3.5 w-3.5" aria-hidden />
                    </button>
                  </div>
                </div>

                <div className="mt-2.5 flex flex-wrap items-center gap-x-2.5 gap-y-1.5 pl-9 text-[12px]">
                  <span className="font-medium text-fg/85">{description}</span>
                  <span className="rounded-md bg-fg/[0.05] px-2 py-0.5 font-mono text-[11px] text-muted ring-1 ring-fg/[0.06]">
                    {detail}
                  </span>
                  <span className="text-faint tabular-nums">
                    Next: {formatDateTime(auto.next_run_at)}
                  </span>
                  {lastStatus ? (
                    <span
                      className={clsx(
                        'rounded-full px-2 py-0.5 text-[10.5px] font-medium leading-[16px]',
                        lastStatus === 'succeeded' && 'bg-emerald-500/15 text-emerald-600 dark:text-emerald-300',
                        lastStatus === 'failed' && 'bg-danger/15 text-danger',
                        lastStatus === 'running' && 'bg-accent/15 text-accent',
                        lastStatus === 'skipped' && 'bg-fg/10 text-muted',
                      )}
                    >
                      last {lastStatus}
                    </span>
                  ) : null}
                </div>

                {auto.prompt ? (
                  <button
                    type="button"
                    onClick={() => openEdit(auto)}
                    title="Click to view and edit full prompt"
                    className="mt-3 ml-9 block w-[calc(100%-2.25rem)] rounded-xl bg-fg/[0.035] px-3 py-2 text-left text-[12px] leading-relaxed text-muted ring-1 ring-fg/[0.05] transition-colors hover:bg-fg/[0.06] hover:text-fg focus-visible:bg-fg/[0.06] focus-visible:outline-none"
                  >
                    <span className="line-clamp-3 whitespace-pre-wrap">{auto.prompt}</span>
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
    </div>
  );
}
