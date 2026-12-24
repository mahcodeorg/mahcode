import { Plus, X } from 'lucide-react';
import type { ReactNode } from 'react';
import { DAY_LONG, DAY_ORDER } from '../../lib/automations/days';
import { SCHEDULE_MODES, scheduleWarnings, type BuilderState, type IntervalUnit, type ScheduleMode } from '../../lib/automations/scheduleBuilder';
import { describeWindow } from '../../lib/automations/windowSummary';
import { Segmented } from '../ui/Segmented';
import { DayPicker, FieldRow, fieldClass } from './formParts';
import { TimezoneSelect } from './TimezoneSelect';

const HOURS = Array.from({ length: 25 }, (_, h) => h);
const clockLabel = (hour: number) => `${hour.toString().padStart(2, '0')}:00`;
const MAX_TIMES = 12;

/** Mode-specific schedule fields + time zone. */
export function ScheduleBuilder({
  state,
  onChange,
  error,
  preview,
}: {
  state: BuilderState;
  onChange: (next: BuilderState) => void;
  /** Validation error from the local builder (shown inline). */
  error?: string;
  /** Live server preview, rendered under the fields. */
  preview?: ReactNode;
}) {
  const set = (patch: Partial<BuilderState>) => onChange({ ...state, ...patch });
  const warnings = scheduleWarnings(state);
  const windowText = describeWindow(state);

  return (
    <div className="space-y-4">
      <Segmented<ScheduleMode> wrap label="Schedule type" options={SCHEDULE_MODES} value={state.mode} onChange={(mode) => set({ mode })} />

      {state.mode === 'interval' && (
        <div className="space-y-4">
          <FieldRow label="Every" htmlFor="sched-every" hint="Minimum 5 minutes">
            <div className="flex max-w-xs gap-2">
              <input
                id="sched-every"
                type="number"
                inputMode="numeric"
                min={1}
                className={`${fieldClass} w-24`}
                value={Number.isFinite(state.every) ? state.every : ''}
                onChange={(e) => set({ every: e.target.value === '' ? Number.NaN : Number(e.target.value) })}
              />
              <select aria-label="Interval unit" className={fieldClass} value={state.unit} onChange={(e) => set({ unit: e.target.value as IntervalUnit })}>
                <option value="minutes">minutes</option>
                <option value="hours">hours</option>
                <option value="days">days</option>
              </select>
            </div>
          </FieldRow>
          <div>
            <label className="flex cursor-pointer items-center gap-2.5 text-[13px] font-medium">
              <input
                type="checkbox"
                checked={state.windowEnabled}
                onChange={(e) => set({ windowEnabled: e.target.checked })}
                className="h-4 w-4 accent-[rgb(var(--accent))]"
              />
              Only during active hours
            </label>
            {state.windowEnabled && (
              <div className="mt-2 flex flex-wrap items-center gap-2 pl-6 text-[13px]">
                <select aria-label="Active from hour" className={fieldClass} value={state.windowStart} onChange={(e) => set({ windowStart: Number(e.target.value) })}>
                  {HOURS.slice(0, 24).map((h) => (
                    <option key={h} value={h}>
                      {clockLabel(h)}
                    </option>
                  ))}
                </select>
                <span className="text-muted">to</span>
                <select aria-label="Active until hour" className={fieldClass} value={state.windowEnd} onChange={(e) => set({ windowEnd: Number(e.target.value) })}>
                  {HOURS.slice(1).map((h) => (
                    <option key={h} value={h}>
                      {clockLabel(h)}
                    </option>
                  ))}
                </select>
              </div>
            )}
            {windowText && <p className="mt-1.5 pl-6 text-[12px] text-muted">{windowText}</p>}
          </div>
          <FieldRow label="On days">
            <DayPicker days={state.intervalDays} onChange={(intervalDays) => set({ intervalDays })} label="Interval days" />
          </FieldRow>
        </div>
      )}

      {state.mode === 'daily' && (
        <div className="space-y-4">
          <FieldRow label="At" hint="Several times must share the same minutes (cron limitation).">
            <ul className="flex flex-wrap gap-2">
              {state.times.map((time, index) => (
                <li key={index} className="flex items-center gap-1">
                  <input
                    type="time"
                    aria-label={`Time ${index + 1}`}
                    className={`${fieldClass} w-[120px]`}
                    value={time}
                    onChange={(e) => set({ times: state.times.map((t, i) => (i === index ? e.target.value : t)) })}
                  />
                  {state.times.length > 1 && (
                    <button
                      type="button"
                      aria-label={`Remove time ${time}`}
                      onClick={() => set({ times: state.times.filter((_, i) => i !== index) })}
                      className="inline-flex h-9 w-9 items-center justify-center rounded-md text-faint hover:bg-raised hover:text-fg"
                    >
                      <X className="h-3.5 w-3.5" />
                    </button>
                  )}
                </li>
              ))}
              {state.times.length < MAX_TIMES && (
                <li>
                  <button
                    type="button"
                    onClick={() => set({ times: [...state.times, nextTime(state.times)] })}
                    className="inline-flex min-h-[40px] items-center gap-1.5 rounded-lg border border-dashed border-border px-3 text-[13px] text-muted hover:bg-raised hover:text-fg can-hover:min-h-[36px]"
                  >
                    <Plus className="h-3.5 w-3.5" /> Add time
                  </button>
                </li>
              )}
            </ul>
          </FieldRow>
          <FieldRow label="On days">
            <DayPicker days={state.days} onChange={(days) => set({ days })} label="Days" />
          </FieldRow>
        </div>
      )}

      {state.mode === 'weekly' && (
        <div className="flex flex-wrap gap-3">
          <FieldRow label="On" htmlFor="sched-weekday">
            <select id="sched-weekday" className={`${fieldClass} w-40`} value={state.weekday} onChange={(e) => set({ weekday: Number(e.target.value) })}>
              {DAY_ORDER.map((day) => (
                <option key={day} value={day}>
                  {DAY_LONG[day]}
                </option>
              ))}
            </select>
          </FieldRow>
          <TimeField value={state.time} onChange={(time) => set({ time })} />
        </div>
      )}

      {state.mode === 'monthly' && (
        <div className="flex flex-wrap gap-3">
          <FieldRow label="Day of month" htmlFor="sched-monthday">
            <input
              id="sched-monthday"
              type="number"
              inputMode="numeric"
              min={1}
              max={31}
              className={`${fieldClass} w-24`}
              value={Number.isFinite(state.monthDay) ? state.monthDay : ''}
              onChange={(e) => set({ monthDay: e.target.value === '' ? Number.NaN : Number(e.target.value) })}
            />
          </FieldRow>
          <TimeField value={state.time} onChange={(time) => set({ time })} />
        </div>
      )}

      {state.mode === 'once' && (
        <FieldRow label="Run at" htmlFor="sched-once" hint="In the time zone below. Runs a single time, then it is removed.">
          <input id="sched-once" type="datetime-local" className={`${fieldClass} w-full max-w-xs`} value={state.onceAt} onChange={(e) => set({ onceAt: e.target.value })} />
        </FieldRow>
      )}

      {state.mode === 'cron' && (
        <FieldRow
          label="Cron expression"
          htmlFor="sched-cron"
          hint={
            <>
              Five fields: minute hour day-of-month month day-of-week. <code className="font-mono">0 9 * * 1-5</code> runs at 09:00 on weekdays;{' '}
              <code className="font-mono">*/15 * * * *</code> every 15 minutes.
            </>
          }
        >
          <input
            id="sched-cron"
            spellCheck={false}
            autoCapitalize="off"
            autoCorrect="off"
            className={`${fieldClass} w-full max-w-sm font-mono`}
            value={state.cronExpr}
            onChange={(e) => set({ cronExpr: e.target.value })}
            placeholder="0 9 * * 1-5"
          />
        </FieldRow>
      )}

      <FieldRow label="Time zone" htmlFor="sched-tz" className="max-w-sm">
        <TimezoneSelect id="sched-tz" value={state.timezone} onChange={(timezone) => set({ timezone })} />
      </FieldRow>

      {error && (
        <p className="text-[12.5px] text-danger" role="alert">
          {error}
        </p>
      )}
      {warnings.map((warning) => (
        <p key={warning} className="text-[12.5px] text-warn">
          {warning}
        </p>
      ))}
      {preview}
    </div>
  );
}

function TimeField({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  return (
    <FieldRow label="At" htmlFor="sched-time">
      <input id="sched-time" type="time" className={`${fieldClass} w-[120px]`} value={value} onChange={(e) => onChange(e.target.value)} />
    </FieldRow>
  );
}

/** A sensible next time to add: one hour after the last, same minutes. */
function nextTime(times: string[]): string {
  const last = times[times.length - 1] ?? '09:00';
  const [h, m] = last.split(':');
  const hour = (Number(h) + 1) % 24;
  return `${hour.toString().padStart(2, '0')}:${m ?? '00'}`;
}
