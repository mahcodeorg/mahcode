// Automation editor form state <-> AutomationInput, plus validation.

import type { Automation, AutomationInput, CatchUpPolicy, OverlapPolicy } from '../../api/automationTypes';
import { buildSchedule, defaultBuilderState, type BuilderState } from './scheduleBuilder';
import { scheduleToBuilder } from './scheduleParse';
import { DEFAULT_TTL_SECONDS, validateTtl } from './ttl';

export interface EditorForm {
  name: string;
  projectId: string;
  prompt: string;
  builder: BuilderState;
  enabled: boolean;
  model: string | null;
  agent: string;
  ttlEnabled: boolean;
  ttlSeconds: number;
  overlap: OverlapPolicy;
  catchUp: CatchUpPolicy;
}

export type FormField = 'name' | 'projectId' | 'prompt' | 'schedule' | 'ttl';
export type FormErrors = Partial<Record<FormField, string>>;

export const NAME_MAX = 120;

export function emptyForm(timezone: string, projectId = '', now = new Date()): EditorForm {
  return {
    name: '',
    projectId,
    prompt: '',
    builder: defaultBuilderState(timezone, now),
    enabled: true,
    model: null,
    agent: '',
    ttlEnabled: false,
    ttlSeconds: DEFAULT_TTL_SECONDS,
    overlap: 'skip',
    catchUp: 'skip',
  };
}

export function formFromAutomation(automation: Automation, timezone: string, now = new Date()): EditorForm {
  return {
    name: automation.name,
    projectId: automation.project_id,
    prompt: automation.prompt,
    builder: scheduleToBuilder(automation.schedule, timezone, now),
    enabled: automation.enabled,
    model: automation.model ?? null,
    agent: automation.agent ?? '',
    ttlEnabled: automation.session_ttl_seconds !== null && automation.session_ttl_seconds !== undefined,
    ttlSeconds: automation.session_ttl_seconds ?? DEFAULT_TTL_SECONDS,
    overlap: automation.overlap ?? 'skip',
    catchUp: automation.catch_up ?? 'skip',
  };
}

/** Prefill for "Duplicate": same settings, a "(copy)" name, starts disabled. */
export function duplicateForm(automation: Automation, timezone: string, now = new Date()): EditorForm {
  return { ...formFromAutomation(automation, timezone, now), name: `${automation.name} (copy)`.slice(0, NAME_MAX), enabled: false };
}

export function validateForm(form: EditorForm): FormErrors {
  const errors: FormErrors = {};
  const name = form.name.trim();
  if (!name) errors.name = 'Give the automation a name';
  else if (name.length > NAME_MAX) errors.name = `Keep the name under ${NAME_MAX} characters`;
  if (!form.projectId) errors.projectId = 'Pick a project';
  if (!form.prompt.trim()) errors.prompt = 'Write the prompt each run sends';
  const schedule = buildSchedule(form.builder);
  if (!schedule.ok) errors.schedule = schedule.error;
  if (form.ttlEnabled) {
    const ttl = validateTtl(form.ttlSeconds);
    if (ttl) errors.ttl = ttl;
  }
  return errors;
}

export function hasErrors(errors: FormErrors): boolean {
  return Object.keys(errors).length > 0;
}

/**
 * Request body for create and edit. PATCH sends the full body too, so a TTL
 * switched off goes out as `session_ttl_seconds: null` (clears it).
 */
export function formToInput(form: EditorForm): AutomationInput | null {
  const schedule = buildSchedule(form.builder);
  if (!schedule.ok || hasErrors(validateForm(form))) return null;
  return {
    name: form.name.trim(),
    project_id: form.projectId,
    prompt: form.prompt,
    schedule: schedule.schedule,
    enabled: form.enabled,
    model: form.model || null,
    agent: form.agent.trim() || null,
    session_ttl_seconds: form.ttlEnabled ? form.ttlSeconds : null,
    overlap: form.overlap,
    catch_up: form.catchUp,
  };
}
