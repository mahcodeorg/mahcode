import { clsx } from 'clsx';
import { CalendarClock, Loader2, Play, Plus, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useState, type FormEvent } from 'react';
import type { Automation, AutomationInput, Schedule } from '../../../api/automationTypes';
import type { ApiClient } from '../../../api/http';

export interface BotSchedulesCardProps {
  api: ApiClient;
  botId: string;
  projectId: string;
  /** Optional preloaded schedules (primarily for tests / instant render). */
  initialSchedules?: readonly Automation[];
}

function formatNextRun(ts: string | null): string {
  if (!ts) return 'unscheduled';
  const date = new Date(ts);
  if (Number.isNaN(date.getTime())) return ts;
  return date.toLocaleString(undefined, { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' });
}

function parseScheduleInput(mode: 'interval' | 'cron', value: string): Schedule | null {
  const trimmed = value.trim();
  if (!trimmed) return null;
  if (mode === 'interval') {
    const minutes = Number.parseInt(trimmed, 10);
    if (!Number.isFinite(minutes) || minutes < 1) return null;
    return { type: 'interval', every_seconds: minutes * 60 };
  }
  return { type: 'cron', expr: trimmed, timezone: Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC' };
}

/** Bot-scoped auto-ping schedules card backed by `/api/automations?target_bot_id=...`. */
export function BotSchedulesCard({ api, botId, projectId, initialSchedules }: BotSchedulesCardProps) {
  const [schedules, setSchedules] = useState<Automation[]>(() => (initialSchedules ? [...initialSchedules] : []));
  const [loading, setLoading] = useState(initialSchedules == null);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  const [name, setName] = useState('');
  const [mode, setMode] = useState<'interval' | 'cron'>('interval');
  const [expr, setExpr] = useState('60');
  const [prompt, setPrompt] = useState('');
  const [submitting, setSubmitting] = useState(false);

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

  const submitNew = async (e: FormEvent) => {
    e.preventDefault();
    const schedule = parseScheduleInput(mode, expr);
    if (!name.trim() || !prompt.trim() || !schedule) {
      setError('Enter a name, valid schedule, and prompt.');
      return;
    }
    setSubmitting(true);
    try {
      const input: AutomationInput = {
        name: name.trim(),
        project_id: projectId,
        prompt: prompt.trim(),
        schedule,
        enabled: true,
        target_bot_id: botId,
      };
      const created = await api.createAutomation(input);
      setSchedules((prev) => [...prev, created]);
      setName('');
      setExpr('60');
      setPrompt('');
      setAdding(false);
      setError(null);
    } catch (err) {
      setError((err as Error).message || 'Could not create schedule');
    } finally {
      setSubmitting(false);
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
          onClick={() => setAdding((v) => !v)}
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

      {adding ? (
        <form onSubmit={submitNew} className="mb-2 space-y-1.5 rounded-lg border border-border/60 bg-fg/[0.03] p-2">
          <input
            type="text"
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="Schedule name"
            aria-label="Schedule name"
            className="w-full rounded-md border border-input-border bg-surface px-2 py-1 text-[12px] text-fg placeholder:text-faint focus:border-accent/70 focus:outline-none"
          />
          <div className="flex gap-1.5">
            <select
              value={mode}
              onChange={(e) => {
                const next = e.target.value as 'interval' | 'cron';
                setMode(next);
                setExpr(next === 'interval' ? '60' : '0 * * * *');
              }}
              aria-label="Schedule type"
              className="rounded-md border border-input-border bg-surface px-1.5 py-1 text-[11px] text-fg focus:outline-none"
            >
              <option value="interval">Every (min)</option>
              <option value="cron">Cron</option>
            </select>
            <input
              type="text"
              value={expr}
              onChange={(e) => setExpr(e.target.value)}
              placeholder={mode === 'interval' ? '60' : '0 9 * * 1-5'}
              aria-label={mode === 'interval' ? 'Interval minutes' : 'Cron expression'}
              className="min-w-0 flex-1 rounded-md border border-input-border bg-surface px-2 py-1 font-mono text-[11px] text-fg placeholder:text-faint focus:border-accent/70 focus:outline-none"
            />
          </div>
          <textarea
            rows={2}
            value={prompt}
            onChange={(e) => setPrompt(e.target.value)}
            placeholder="Ping prompt to send to the bot..."
            aria-label="Schedule prompt"
            className="w-full resize-y rounded-md border border-input-border bg-surface px-2 py-1 text-[12px] text-fg placeholder:text-faint focus:border-accent/70 focus:outline-none"
          />
          <div className="flex justify-end gap-1.5">
            <button
              type="button"
              onClick={() => setAdding(false)}
              className="rounded-md px-2 py-1 text-[11px] text-muted hover:text-fg"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={submitting}
              className="inline-flex items-center gap-1 rounded-md bg-accent px-2 py-1 text-[11px] font-medium text-accent-fg disabled:opacity-50"
            >
              {submitting ? <Loader2 className="h-3 w-3 animate-spin" /> : null}
              Save
            </button>
          </div>
        </form>
      ) : null}

      {loading ? (
        <p className="px-0.5 py-1 text-[12px] text-faint">Loading schedules…</p>
      ) : schedules.length === 0 ? (
        <p className="px-0.5 py-1 text-[12px] text-faint">No auto-ping schedules yet.</p>
      ) : (
        <ul className="space-y-0.5" aria-label="Schedule list">
          {schedules.map((auto) => {
            const busy = busyId === auto.id;
            const lastStatus = auto.last_run?.status;
            return (
              <li
                key={auto.id}
                className="rounded-md px-1.5 py-1.5 text-[12px] transition-colors hover:bg-fg/[0.05]"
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
                  <span className="min-w-0 flex-1 truncate font-medium text-fg/90">{auto.name}</span>
                  <button
                    type="button"
                    title="Run now"
                    aria-label={`Run ${auto.name} now`}
                    disabled={busy}
                    onClick={() => void runNow(auto)}
                    className="inline-flex h-5 w-5 items-center justify-center rounded text-faint hover:bg-fg/[0.07] hover:text-fg disabled:opacity-40"
                  >
                    {busy ? <Loader2 className="h-3 w-3 animate-spin" /> : <Play className="h-3 w-3" />}
                  </button>
                  <button
                    type="button"
                    title="Delete schedule"
                    aria-label={`Delete ${auto.name}`}
                    disabled={busy}
                    onClick={() => void remove(auto)}
                    className="inline-flex h-5 w-5 items-center justify-center rounded text-faint hover:bg-danger/10 hover:text-danger disabled:opacity-40"
                  >
                    <Trash2 className="h-3 w-3" />
                  </button>
                </div>
                <div className="mt-0.5 flex flex-wrap items-center gap-x-1.5 gap-y-0.5 pl-7 text-[11px] text-faint">
                  <span className="truncate">{auto.schedule_description}</span>
                  <span>· next {formatNextRun(auto.next_run_at)}</span>
                  {lastStatus ? (
                    <span
                      className={clsx(
                        lastStatus === 'succeeded' && 'text-success',
                        lastStatus === 'failed' && 'text-danger',
                        lastStatus === 'running' && 'text-accent',
                      )}
                    >
                      · last {lastStatus}
                    </span>
                  ) : null}
                </div>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
