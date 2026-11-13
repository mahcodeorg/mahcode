import { describe, expect, it } from 'vitest';
import { duplicateForm, emptyForm, formFromAutomation, formToInput, validateForm } from './editorForm';
import { automation } from './fixtures.testutil';

const NOW = new Date(Date.UTC(2026, 10, 13, 12));

describe('editor form', () => {
  it('requires name, project and prompt', () => {
    const errors = validateForm(emptyForm('UTC', '', NOW));
    expect(Object.keys(errors).sort()).toEqual(['name', 'projectId', 'prompt']);
    expect(formToInput(emptyForm('UTC', '', NOW))).toBeNull();
  });

  it('builds the request body; TTL off sends null to clear it', () => {
    const form = { ...emptyForm('UTC', 'p1', NOW), name: ' Triage ', prompt: 'Go', agent: ' ' };
    expect(formToInput(form)).toEqual({
      name: 'Triage',
      project_id: 'p1',
      prompt: 'Go',
      schedule: { type: 'cron', expr: '0 9 * * 1-5', timezone: 'UTC' },
      enabled: true,
      model: null,
      agent: null,
      session_ttl_seconds: null,
      overlap: 'skip',
      catch_up: 'skip',
    });
    expect(formToInput({ ...form, ttlEnabled: true, ttlSeconds: 3600 })?.session_ttl_seconds).toBe(3600);
  });

  it('reports TTL and schedule errors', () => {
    const form = { ...emptyForm('UTC', 'p1', NOW), name: 'x', prompt: 'y', ttlEnabled: true, ttlSeconds: 60 };
    expect(validateForm(form).ttl).toMatch(/5 minutes/);
    const bad = { ...form, ttlEnabled: false, builder: { ...form.builder, mode: 'cron' as const, cronExpr: '* *' } };
    expect(validateForm(bad).schedule).toMatch(/5 fields/);
  });

  it('round-trips an existing automation', () => {
    const a = automation({ session_ttl_seconds: 21_600, model: 'anthropic/x', agent: 'coder', overlap: 'allow', catch_up: 'run_once' });
    const form = formFromAutomation(a, 'UTC', NOW);
    expect(form.builder.mode).toBe('daily');
    expect(form.builder.timezone).toBe('Europe/Berlin');
    expect(form.ttlEnabled).toBe(true);
    expect(formToInput(form)).toMatchObject({ schedule: a.schedule, session_ttl_seconds: 21_600, model: 'anthropic/x', agent: 'coder', overlap: 'allow', catch_up: 'run_once' });
  });

  it('duplicates as a disabled copy', () => {
    const form = duplicateForm(automation(), 'UTC', NOW);
    expect(form.name).toBe('Morning triage (copy)');
    expect(form.enabled).toBe(false);
  });
});
