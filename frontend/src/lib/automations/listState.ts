// Automations list state: load results, local edits, and socket events.

import type { Automation, AutomationRun } from '../../api/automationTypes';
import { isAutomationsUnsupported } from './errors';

export type ListStatus = 'loading' | 'ready' | 'unsupported' | 'error';

export interface AutomationsState {
  status: ListStatus;
  automations: Automation[];
  error: string | null;
}

export type AutomationsAction =
  | { type: 'loaded'; automations: Automation[] }
  | { type: 'failed'; error: unknown }
  | { type: 'upsert'; automation: Automation }
  | { type: 'remove'; id: string }
  | { type: 'run'; run: AutomationRun };

export const INITIAL_AUTOMATIONS: AutomationsState = { status: 'loading', automations: [], error: null };

/** Stable order: name, then id. */
function sorted(list: Automation[]): Automation[] {
  return [...list].sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }) || a.id.localeCompare(b.id));
}

export function automationsReducer(state: AutomationsState, action: AutomationsAction): AutomationsState {
  switch (action.type) {
    case 'loaded':
      return { status: 'ready', automations: sorted(action.automations), error: null };
    case 'failed':
      if (isAutomationsUnsupported(action.error)) return { status: 'unsupported', automations: [], error: null };
      // Keep showing what we had; surface the error alongside.
      return {
        ...state,
        status: state.automations.length ? 'ready' : 'error',
        error: action.error instanceof Error ? action.error.message : String(action.error),
      };
    case 'upsert':
      return { ...state, status: 'ready', automations: sorted([action.automation, ...state.automations.filter((a) => a.id !== action.automation.id)]) };
    case 'remove':
      return { ...state, automations: state.automations.filter((a) => a.id !== action.id) };
    case 'run':
      return {
        ...state,
        automations: state.automations.map((a) => (a.id === action.run.automation_id ? { ...a, last_run: action.run } : a)),
      };
  }
}

export const AUTOMATION_EVENTS = new Set(['automation_updated', 'automation_run', 'automation_deleted', 'automation_created']);

export interface AutomationEvent {
  type: string;
  automationId: string | null;
  automation: Automation | null;
  run: AutomationRun | null;
}

/**
 * Recognizes an automation event on the shared socket, whether it arrives as
 * `{kind:"event", type:"automation_run", …}` or a bare `{kind:"automation_run"}`.
 */
export function automationEventOf(message: unknown): AutomationEvent | null {
  if (!message || typeof message !== 'object') return null;
  const record = message as Record<string, unknown>;
  const type = typeof record.type === 'string' && AUTOMATION_EVENTS.has(record.type) ? record.type : typeof record.kind === 'string' && AUTOMATION_EVENTS.has(record.kind) ? record.kind : null;
  if (!type) return null;
  const automation = isObject(record.automation) && typeof record.automation.id === 'string' ? (record.automation as unknown as Automation) : null;
  const run = isObject(record.run) && typeof record.run.id === 'string' ? (record.run as unknown as AutomationRun) : null;
  const automationId =
    typeof record.automation_id === 'string' ? record.automation_id : automation?.id ?? run?.automation_id ?? null;
  return { type, automationId, automation, run };
}

function isObject(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === 'object';
}

/** Names by id, for session badges and headers. */
export function automationNames(list: Automation[]): Map<string, string> {
  return new Map(list.map((a) => [a.id, a.name]));
}

/** Projects that have automations (filter chips), in first-seen order. */
export function automationProjects(list: Automation[]): { id: string; name: string }[] {
  const seen = new Map<string, string>();
  for (const a of list) if (!seen.has(a.project_id)) seen.set(a.project_id, a.project_name);
  return [...seen].map(([id, name]) => ({ id, name }));
}
