import { clsx } from 'clsx';
import { CalendarClock, ChevronRight, Plus } from 'lucide-react';
import { useEffect, useState } from 'react';
import type { Automation } from '../../../api/automationTypes';
import type { ApiClient } from '../../../api/http';

export { formatScheduleDetail } from './BotSchedulesTab';

export interface BotSchedulesCardProps {
  api: ApiClient;
  botId: string;
  /** Opens Bot Settings on the Schedules tab. */
  onOpenSchedules?: () => void;
  /** Opens the create (`null`) or edit dialog, rendered by the overview's host. */
  onOpenSchedule?: (editing: Automation | null, onSaved: (saved: Automation, isEdit: boolean) => void) => void;
  /** Optional preloaded schedules (primarily for tests / instant render). */
  initialSchedules?: readonly Automation[];
  /** Increment to refresh the count after changes made inside Bot Settings or dialogs. */
  refreshKey?: number;
}

/** Compact single-row schedule summary badge for `BotOverview`. */
export function BotSchedulesCard({
  api,
  botId,
  onOpenSchedules,
  onOpenSchedule,
  initialSchedules,
  refreshKey = 0,
}: BotSchedulesCardProps) {
  const [schedules, setSchedules] = useState<Automation[]>(() => (initialSchedules ? [...initialSchedules] : []));
  const [loading, setLoading] = useState(initialSchedules == null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (initialSchedules != null && refreshKey === 0) return;
    if (typeof api?.listAutomations !== 'function') return;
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
  }, [api, botId, initialSchedules, refreshKey]);

  const handleSaved = (saved: Automation, isEdit: boolean) => {
    setSchedules((prev) => (isEdit ? prev.map((a) => (a.id === saved.id ? saved : a)) : [...prev, saved]));
    setError(null);
  };

  const openCreate = () => {
    if (onOpenSchedule) {
      onOpenSchedule(null, handleSaved);
    } else {
      onOpenSchedules?.();
    }
  };

  const hasSchedules = schedules.length > 0;

  return (
    <section aria-label="Bot schedules" className="px-2 py-1">
      <div className="flex items-center justify-between gap-2">
        <button
          type="button"
          onClick={() => onOpenSchedules?.()}
          title="Manage schedules in Bot settings"
          className="group flex min-w-0 flex-1 items-center gap-2 rounded-md px-1 py-1 text-left transition-colors hover:bg-fg/[0.05] focus-visible:bg-fg/[0.07] focus-visible:outline-none"
        >
          <CalendarClock className="h-3.5 w-3.5 shrink-0 text-muted transition-colors group-hover:text-fg" aria-hidden />
          <span className="text-[11px] font-semibold uppercase tracking-wider text-faint transition-colors group-hover:text-fg">
            Schedules
          </span>
          <span
            className={clsx(
              'rounded-full px-1.5 text-[11px] leading-[18px] tabular-nums transition-colors',
              hasSchedules
                ? 'bg-emerald-500/15 font-semibold text-emerald-600 ring-1 ring-emerald-500/25 dark:text-emerald-300'
                : 'bg-fg/10 font-medium text-muted',
            )}
          >
            {loading ? '…' : schedules.length}
          </span>
          <ChevronRight
            className="h-3.5 w-3.5 shrink-0 text-faint opacity-0 transition-opacity group-hover:opacity-100 group-focus-visible:opacity-100"
            aria-hidden
          />
        </button>

        <button
          type="button"
          onClick={openCreate}
          className="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-md px-1.5 py-0.5 text-[11px] font-medium text-accent transition-colors hover:bg-fg/[0.05] focus-visible:bg-fg/[0.07] focus-visible:outline-none"
        >
          <Plus className="h-3 w-3" aria-hidden />
          Add
        </button>
      </div>

      {error ? (
        <p role="alert" className="mt-1 rounded-md bg-danger/10 px-2 py-0.5 text-[11px] text-danger">
          {error}
        </p>
      ) : null}
    </section>
  );
}
