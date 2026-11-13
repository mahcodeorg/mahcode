import { ChevronRight } from 'lucide-react';
import { useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { Automation, AutomationInput } from '../../api/automationTypes';
import { ApiError, type ApiClient } from '../../api/http';
import type { ModelInfo, ProjectRecord } from '../../api/types';
import { formToInput, hasErrors, NAME_MAX, validateForm, type EditorForm } from '../../lib/automations/editorForm';
import { automationErrorMessage } from '../../lib/automations/errors';
import { buildSchedule } from '../../lib/automations/scheduleBuilder';
import { ModelPicker } from '../session/ModelPicker';
import { Button, Spinner } from '../ui/primitives';
import { Switch } from '../ui/Switch';
import { FieldRow, RadioList, Section, fieldClass } from './formParts';
import { ScheduleBuilder } from './ScheduleBuilder';
import { SchedulePreview } from './SchedulePreview';
import { TtlField } from './TtlField';
import { previewBlocksSave, useSchedulePreview } from './useSchedulePreview';

/** Textarea that grows with its content (up to a cap, then scrolls). */
function AutoTextarea(props: React.TextareaHTMLAttributes<HTMLTextAreaElement> & { value: string }) {
  const ref = useRef<HTMLTextAreaElement>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = `${Math.min(el.scrollHeight + 2, 420)}px`;
  }, [props.value]);
  return <textarea ref={ref} rows={4} {...props} />;
}

export function AutomationEditor({
  api,
  initial,
  editing,
  projects,
  models,
  onSave,
  onCancel,
}: {
  api: ApiClient;
  initial: EditorForm;
  /** Editing an existing automation (vs. creating). */
  editing: boolean;
  projects: ProjectRecord[];
  models: ModelInfo[];
  onSave: (input: AutomationInput) => Promise<Automation>;
  onCancel: () => void;
}) {
  const [form, setForm] = useState(initial);
  const [submitted, setSubmitted] = useState(false);
  const [saving, setSaving] = useState(false);
  // Advanced starts open when it holds non-default values.
  const [advancedOpen] = useState(() => initial.builder.activeFrom !== '' || initial.builder.activeUntil !== '' || initial.agent !== '' || initial.overlap !== 'skip' || initial.catchUp !== 'skip');
  const [serverError, setServerError] = useState<{ field: 'schedule' | 'form'; message: string } | null>(null);
  const set = (patch: Partial<EditorForm>) => {
    setForm((current) => ({ ...current, ...patch }));
    setServerError(null);
  };

  const errors = validateForm(form);
  const built = useMemo(() => buildSchedule(form.builder), [form.builder]);
  const preview = useSchedulePreview(api, built.ok ? built.schedule : null);
  const blocked = !built.ok || previewBlocksSave(preview);
  const shown = submitted ? errors : {};

  const save = async () => {
    setSubmitted(true);
    const input = formToInput(form);
    if (!input || hasErrors(errors) || blocked) return;
    setSaving(true);
    try {
      await onSave(input);
    } catch (error) {
      const code = error instanceof ApiError ? error.code : undefined;
      setServerError({ field: code === 'invalid_schedule' ? 'schedule' : 'form', message: automationErrorMessage(error) });
    } finally {
      setSaving(false);
    }
  };

  return (
    <form
      className="flex min-h-0 flex-1 flex-col"
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
      noValidate
    >
      <div className="scroll-thin min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto w-full max-w-2xl space-y-4 px-3 py-4 sm:px-6">
          <Section title="What to run">
            <FieldRow label="Name" htmlFor="auto-name" error={shown.name}>
              <input
                id="auto-name"
                className={`${fieldClass} w-full`}
                value={form.name}
                maxLength={NAME_MAX}
                placeholder="Morning triage"
                autoFocus={!editing}
                onChange={(e) => set({ name: e.target.value })}
              />
            </FieldRow>
            <FieldRow label="Project" htmlFor="auto-project" error={shown.projectId} hint="Each run starts a new session in this project.">
              <select id="auto-project" className={`${fieldClass} w-full`} value={form.projectId} onChange={(e) => set({ projectId: e.target.value })}>
                <option value="" disabled>
                  Choose a project…
                </option>
                {projects.map((project) => (
                  <option key={project.id} value={project.id}>
                    {project.name}
                  </option>
                ))}
              </select>
            </FieldRow>
            <FieldRow label="Prompt" htmlFor="auto-prompt" error={shown.prompt} hint="Sent as the first message of every run.">
              <AutoTextarea
                id="auto-prompt"
                className={`${fieldClass} min-h-[110px] w-full resize-y py-2 font-mono !text-[13px] leading-relaxed`}
                value={form.prompt}
                placeholder="Summarize new GitHub issues and failing CI runs since yesterday."
                onChange={(e) => set({ prompt: e.target.value })}
              />
            </FieldRow>
          </Section>

          <Section title="Schedule">
            <ScheduleBuilder
              state={form.builder}
              onChange={(builder) => set({ builder })}
              error={!built.ok ? built.error : serverError?.field === 'schedule' ? serverError.message : undefined}
              preview={built.ok ? <SchedulePreview state={preview} timeZone={form.builder.timezone} /> : null}
            />
          </Section>

          <Section title="Run settings">
            <FieldRow label="Model" hint="Leave on the default to use the daemon’s active model.">
              <div className="flex flex-wrap items-center gap-1">
                <div className="rounded-lg border border-border">
                  <ModelPicker models={models} value={form.model} onChange={(model) => set({ model })} placement="down" />
                </div>
                {form.model && (
                  <Button variant="ghost" className="min-h-[36px] px-2 text-[13px]" onClick={() => set({ model: null })}>
                    Use default
                  </Button>
                )}
              </div>
            </FieldRow>
            <TtlField
              enabled={form.ttlEnabled}
              seconds={form.ttlSeconds}
              error={shown.ttl}
              onChange={(ttlEnabled, ttlSeconds) => set({ ttlEnabled, ttlSeconds })}
            />
            <div className="flex items-start justify-between gap-3">
              <div>
                <div className="text-[13px] font-medium">Enabled</div>
                <p className="text-[12px] text-muted">Paused automations keep their settings but do not run on schedule.</p>
              </div>
              <Switch checked={form.enabled} onChange={(enabled) => set({ enabled })} label="Enabled" />
            </div>
          </Section>

          <details className="group rounded-xl border border-border bg-surface px-4 sm:px-5" open={advancedOpen || undefined}>
            <summary className="flex min-h-[48px] cursor-pointer list-none items-center gap-2 text-[14px] font-semibold [&::-webkit-details-marker]:hidden">
              <ChevronRight className="h-4 w-4 text-muted transition-transform group-open:rotate-90" aria-hidden />
              Advanced
            </summary>
            <div className="space-y-5 pb-4">
              <RadioList
                name="overlap"
                label="If the previous run is still running"
                value={form.overlap}
                onChange={(overlap) => set({ overlap })}
                options={[
                  { id: 'skip', label: 'Skip this run' },
                  { id: 'allow', label: 'Allow parallel runs' },
                ]}
              />
              <RadioList
                name="catch-up"
                label="After the daemon was offline"
                value={form.catchUp}
                onChange={(catchUp) => set({ catchUp })}
                options={[
                  { id: 'skip', label: 'Skip missed runs' },
                  { id: 'run_once', label: 'Run once', hint: 'One catch-up run, however many times were missed.' },
                ]}
              />
              {form.builder.mode !== 'once' && (
                <div>
                  <div className="mb-1.5 text-[13px] font-medium">Active between</div>
                  <div className="flex flex-wrap items-center gap-2 text-[13px]">
                    <input
                      type="date"
                      aria-label="Active from date"
                      className={fieldClass}
                      value={form.builder.activeFrom}
                      onChange={(e) => set({ builder: { ...form.builder, activeFrom: e.target.value } })}
                    />
                    <span className="text-muted">and</span>
                    <input
                      type="date"
                      aria-label="Active until date"
                      className={fieldClass}
                      value={form.builder.activeUntil}
                      onChange={(e) => set({ builder: { ...form.builder, activeUntil: e.target.value } })}
                    />
                  </div>
                  <p className="mt-1 text-[12px] text-muted">Optional. Both days included, in the schedule&rsquo;s time zone.</p>
                </div>
              )}
              <FieldRow label="Agent profile" htmlFor="auto-agent" hint="Optional agent name from .mahcode/agents; empty uses the default agent.">
                <input
                  id="auto-agent"
                  className={`${fieldClass} w-full max-w-xs`}
                  value={form.agent}
                  spellCheck={false}
                  autoCapitalize="off"
                  placeholder="Default"
                  onChange={(e) => set({ agent: e.target.value })}
                />
              </FieldRow>
            </div>
          </details>
        </div>
      </div>

      <div className="pb-safe shrink-0 border-t border-border bg-bg">
        <div className="mx-auto flex w-full max-w-2xl items-center gap-2 px-3 py-2.5 sm:px-6">
          <p className="min-w-0 flex-1 truncate text-[12.5px] text-danger" role="alert">
            {serverError?.field === 'form' ? serverError.message : submitted && hasErrors(errors) ? 'Fix the highlighted fields' : ''}
          </p>
          <Button variant="ghost" onClick={onCancel}>
            Cancel
          </Button>
          <Button variant="primary" type="submit" disabled={saving || blocked}>
            {saving && <Spinner className="h-4 w-4" />}
            {editing ? 'Save changes' : 'Create automation'}
          </Button>
        </div>
      </div>
    </form>
  );
}
