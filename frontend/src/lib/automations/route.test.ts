import { describe, expect, it } from 'vitest';
import { automationHash, parseAutomationHash, type AutomationRoute } from './route';

describe('automation routes', () => {
  const routes: AutomationRoute[] = [
    { kind: 'list' },
    { kind: 'new' },
    { kind: 'new', from: 'a1' },
    { kind: 'detail', id: 'a1' },
    { kind: 'edit', id: 'abc-123' },
  ];

  it.each(routes)('round-trips %o', (route) => {
    expect(parseAutomationHash(automationHash(route))).toEqual(route);
  });

  it('ignores session and unknown hashes', () => {
    expect(parseAutomationHash('#/s/00000000-0000-0000-0000-000000000000')).toBeNull();
    expect(parseAutomationHash('#/')).toBeNull();
    expect(parseAutomationHash('#/automations/a/b/c')).toBeNull();
    expect(parseAutomationHash('#/automations/')).toEqual({ kind: 'list' });
  });
});
