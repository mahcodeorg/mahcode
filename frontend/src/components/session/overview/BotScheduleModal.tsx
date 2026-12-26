import { CalendarClock, Loader2, X } from 'lucide-react';
import { useEffect, useMemo, useState, type FormEvent } from 'react';
import { createPortal } from 'react-dom';
import type { Automation, AutomationInput } from '../../../api/automationTypes';
import type { ApiClient } from '../../../api/http';
import { NAME_MAX } from '../../../lib/automations/editorForm';
import { automationErrorMessage } from '../../../lib/automations/errors';
import { buildSchedule, defaultBuilderState, type BuilderState } from '../../../lib/automations/scheduleBuilder';
import { scheduleToBuilder } from '../../../lib/automations/scheduleParse';
import { browserTimeZone } from '../../../lib/automations/zonedTime';
import { ScheduleBuilder } from '../../automations/ScheduleBuilder';
import { SchedulePreview } from '../../automations/SchedulePreview';
import { previewBlocksSave, useSchedulePreview } from '../../automations/useSchedulePreview';
import { Switch } from '../../ui/Switch';

export interface BotScheduleModalProps {
  open: boolean;
  api: ApiClient;
  botId: string;
  projectId: string;
  editing: Automation | null;
  onSaved: (automation: Automation, isEdit: boolean) => void;
  onClose: () => void;
}

export interface BotScheduleFormProps {
  api: ApiClient;
  botId: string;
  projectId: string;
  editing: Automation | null;
  onSaved: (automation: Automation, isEdit: boolean) => void;
  onClose: () => void;
}

const INPUT_CLASS =
  'w-full rounded-lg border border-input-border bg-surface px-3 py-2 text-[13px] text-fg placeholder:text-faint focus:border-accent/70 focus:outline-none disabled:opacity-50';

function formatAnchor(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return date.toLocaleString(undefined, {
    year: 'numeric',
    month: 'short',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  });
}

/**
 * Pure form body for creating or editing a bot schedule (exported separately
 * so SSR unit tests can render both create and edit states directly).
 */
export function BotScheduleForm({
  api,
  botId,
  projectId,
  editing,
  onSaved,
  onClose,
}: BotScheduleFormProps) {
  const fallbackTz = useMemo(() => browserTimeZone(), []);
  const [name, setName] = useState(() => editing?.name ?? '');
  const [enabled, setEnabled] = useState(() => editing?.enabled ?? true);
  const [prompt, setPrompt] = useState(() => editing?.prompt ?? '');
  const [builder, setBuilder] = useState<BuilderState>(() =>
    editing ? scheduleToBuilder(editing.schedule, fallbackTz) : defaultBuilderState(fallbackTz),
  );
  const [submitted, setSubmitted] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const built = useMemo(() => buildSchedule(builder), [builder]);
  const preview = useSchedulePreview(api, built.ok ? built.schedule : null);
  const blocked = !built.ok || previewBlocksSave(preview);

  const nameError = submitted && !name.trim() ? 'Give the schedule a name.' : undefined;
  const promptError = submitted && !prompt.trim() ? 'Write the prompt to send to the bot.' : undefined;

  const handleSubmit = async (event: FormEvent) => {
    event.preventDefault();
    setSubmitted(true);
    setError(null);

    const trimmedName = name.trim();
    const trimmedPrompt = prompt.trim();
    if (!trimmedName || !trimmedPrompt || !built.ok || previewBlocksSave(preview)) {
      return;
    }

    setSubmitting(true);
    try {
      if (editing) {
        const updated = await api.updateAutomation(editing.id, {
          name: trimmedName,
          prompt: trimmedPrompt,
          schedule: built.schedule,
          enabled,
        });
        onSaved(updated, true);
      } else {
        const input: AutomationInput = {
          name: trimmedName,
          project_id: projectId,
          prompt: trimmedPrompt,
          schedule: built.schedule,
          enabled,
          target_bot_id: botId,
        };
        const created = await api.createAutomation(input);
        onSaved(created, false);
      }
      onClose();
    } catch (err) {
      setError(automationErrorMessage(err) || 'Could not save schedule');
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <form onSubmit={(event) => void handleSubmit(event)} noValidate className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 items-center justify-between gap-3 border-b border-border/60 px-5 py-3.5">
        <div className="flex min-w-0 items-center gap-2.5">
          <span className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-accent/12 text-accent">
            <CalendarClock className="h-4 w-4" aria-hidden />
          </span>
          <div className="min-w-0">
            <h2 className="truncate text-[14px] font-semibold text-fg">
              {editing ? 'Edit schedule' : 'New schedule'}
            </h2>
            <p className="truncate text-[11.5px] text-faint">
              Configure when this bot runs and the exact prompt it receives.
            </p>
          </div>
        </div>
        <button
          type="button"
          onClick={onClose}
          aria-label="Close"
          className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-muted transition-colors hover:bg-fg/10 hover:text-fg focus-visible:bg-fg/10 focus-visible:outline-none"
        >
          <X className="h-4 w-4" aria-hidden />
        </button>
      </div>

      <div className="scroll-thin min-h-0 flex-1 space-y-5 overflow-y-auto px-5 py-4">
        {error ? (
          <p role="alert" className="rounded-lg border border-danger/30 bg-danger/10 px-3 py-2 text-[12px] text-danger">
            {error}
          </p>
        ) : null}

        <div className="flex flex-col gap-4 sm:flex-row sm:items-start">
          <div className="min-w-0 flex-1">
            <label htmlFor="bot-sched-name" className="mb-1.5 block text-[12.5px] font-medium text-fg">
              Name
            </label>
            <input
              id="bot-sched-name"
              type="text"
              value={name}
              maxLength={NAME_MAX}
              onChange={(event) => {
                setName(event.target.value);
                setError(null);
              }}
              placeholder="Morning status check"
              autoFocus
              className={INPUT_CLASS}
            />
            {nameError ? (
              <p className="mt-1 text-[11.5px] text-danger" role="alert">
                {nameError}
              </p>
            ) : null}
          </div>

          <div className="flex shrink-0 items-center justify-between gap-3 rounded-lg bg-fg/[0.03] px-3 py-2 ring-1 ring-fg/[0.06] sm:mt-[26px]">
            <span className="text-[12.5px] font-medium text-fg">Enabled</span>
            <Switch checked={enabled} onChange={setEnabled} label="Enabled" />
          </div>
        </div>

        <div className="space-y-3 rounded-xl border border-border/60 bg-fg/[0.02] p-4">
          <div className="text-[12px] font-semibold uppercase tracking-wider text-faint">Schedule</div>
          <ScheduleBuilder
            state={builder}
            onChange={(next) => {
              setBuilder(next);
              setError(null);
            }}
            error={!built.ok ? built.error : undefined}
            preview={built.ok ? <SchedulePreview state={preview} timeZone={builder.timezone} /> : null}
          />
          {builder.mode === 'interval' && builder.startAt ? (
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg bg-fg/[0.04] px-3 py-2 text-[11.5px] text-muted">
              <span>
                Anchor: <span className="font-mono text-fg/85">{formatAnchor(builder.startAt)}</span>
                <span className="ml-1.5 text-faint">({builder.startAt})</span>
              </span>
              <button
                type="button"
                onClick={() => setBuilder((prev) => ({ ...prev, startAt: null }))}
                className="rounded px-1.5 py-0.5 text-[11px] font-medium text-muted transition-colors hover:bg-fg/[0.08] hover:text-fg"
              >
                Clear anchor
              </button>
            </div>
          ) : null}
        </div>

        <div>
          <label htmlFor="bot-sched-prompt" className="mb-1.5 block text-[12.5px] font-medium text-fg">
            Prompt
          </label>
          <textarea
            id="bot-sched-prompt"
            rows={6}
            value={prompt}
            onChange={(event) => {
              setPrompt(event.target.value);
              setError(null);
            }}
            placeholder="Write the full instructions to send to this bot on every scheduled run…"
            className={`${INPUT_CLASS} min-h-[140px] resize-y font-mono !text-[12.5px] leading-relaxed`}
          />
          {promptError ? (
            <p className="mt-1 text-[11.5px] text-danger" role="alert">
              {promptError}
            </p>
          ) : null}
        </div>
      </div>

      <div className="flex shrink-0 items-center justify-end gap-2 border-t border-border/60 px-5 py-3">
        <button
          type="button"
          onClick={onClose}
          disabled={submitting}
          className="rounded-lg px-3 py-1.5 text-[12.5px] font-medium text-muted transition-colors hover:bg-fg/[0.06] hover:text-fg disabled:opacity-50"
        >
          Cancel
        </button>
        <button
          type="submit"
          disabled={submitting || blocked}
          className="inline-flex items-center gap-1.5 rounded-lg bg-accent px-3.5 py-1.5 text-[12.5px] font-medium text-accent-fg transition-opacity hover:opacity-90 disabled:opacity-50"
        >
          {submitting ? <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden /> : null}
          {editing ? 'Save changes' : 'Create schedule'}
        </button>
      </div>
    </form>
  );
}

/**
 * Full-featured modal dialog for creating and editing a bot's schedules.
 */
export function BotScheduleModal({
  open,
  api,
  botId,
  projectId,
  editing,
  onSaved,
  onClose,
}: BotScheduleModalProps) {
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        onClose();
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [open, onClose]);

  if (!open || typeof document === 'undefined') return null;

  return createPortal(
    <div
      role="dialog"
      aria-modal="true"
      aria-label={editing ? `Edit schedule ${editing.name}` : 'New schedule'}
      className="kb-dialog fixed inset-0 z-[60] flex items-center justify-center bg-black/50 p-4"
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div className="kb-max flex max-h-[90vh] w-[min(94vw,640px)] flex-col overflow-hidden rounded-xl border border-border bg-[rgb(var(--panel))] shadow-floating">
        <BotScheduleForm
          key={editing?.id ?? 'new'}
          api={api}
          botId={botId}
          projectId={projectId}
          editing={editing}
          onSaved={onSaved}
          onClose={onClose}
        />
      </div>
    </div>,
    document.body,
  );
}
