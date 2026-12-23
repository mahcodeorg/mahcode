import type { ReactElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { DEFAULT_USAGE_PREFS, type UsageOverview, type UsagePrefs } from '../../api/usage';
import allOkFixture from '../../test/fixtures/usage/all-ok.json';
import { callComponent } from '../../testutil/callComponent';
import { Switch } from '../ui/Switch';
import { UsageSettings } from './UsageSettings';

const allOk = allOkFixture as UsageOverview;
const providersFromFixture = allOk.providers.map((p) => ({
  id: p.id,
  label: p.label,
  status: p.status,
}));

function findElements(
  node: unknown,
  predicate: (el: ReactElement<Record<string, unknown>>) => boolean,
): ReactElement<Record<string, unknown>>[] {
  const out: ReactElement<Record<string, unknown>>[] = [];
  if (Array.isArray(node)) {
    for (const child of node) out.push(...findElements(child, predicate));
    return out;
  }
  if (!node || typeof node !== 'object' || !('type' in node)) return out;
  const el = node as ReactElement<Record<string, unknown>>;
  if (predicate(el)) out.push(el);
  if (el.props && 'children' in el.props) {
    out.push(...findElements(el.props.children, predicate));
  }
  return out;
}

describe('UsageSettings', () => {
  it('renders providers in prefs.order and shows Not configured for missing/unconfigured providers', () => {
    const prefs: UsagePrefs = {
      mode: 'used',
      hidden: ['codex'],
      order: ['opencode-go', 'claude', 'antigravity', 'codex'],
    };

    const html = renderToStaticMarkup(
      <UsageSettings
        prefs={prefs}
        providers={[
          providersFromFixture[0]!, // claude (ok)
          { id: 'opencode-go', label: 'OpenCode Go', status: 'not_configured' },
        ]}
        onChange={() => undefined}
      />,
    );

    expect(html).toContain('Usage panel');
    expect(html).toContain('Default mode');
    expect(html).toContain('Used');
    expect(html).toContain('Left');
    expect(html).toContain('Not configured');

    const opencodePos = html.indexOf('OpenCode Go');
    const claudePos = html.indexOf('Claude');
    const antigravityPos = html.indexOf('Antigravity');
    const codexPos = html.indexOf('Codex');
    expect(opencodePos).toBeGreaterThan(-1);
    expect(opencodePos).toBeLessThan(claudePos);
    expect(claudePos).toBeLessThan(antigravityPos);
    expect(antigravityPos).toBeLessThan(codexPos);
  });

  it('calls onChange with updated prefs for mode toggle, hide switch, and move up/down buttons', () => {
    const onChange = vi.fn();
    const tree = callComponent(UsageSettings, {
      prefs: DEFAULT_USAGE_PREFS,
      providers: providersFromFixture,
      onChange,
    });

    const leftBtn = findElements(
      tree,
      (el) => el.type === 'button' && el.props['data-mode'] === 'left',
    )[0]!;
    (leftBtn.props.onClick as () => void)();
    expect(onChange).toHaveBeenLastCalledWith({
      ...DEFAULT_USAGE_PREFS,
      mode: 'left',
    });

    const codexSwitch = findElements(
      tree,
      (el) => el.type === Switch && el.props.label === 'Show Codex',
    )[0]!;
    (codexSwitch.props.onChange as (checked: boolean) => void)(false);
    expect(onChange).toHaveBeenLastCalledWith({
      ...DEFAULT_USAGE_PREFS,
      hidden: ['codex'],
    });

    const moveClaudeUp = findElements(
      tree,
      (el) => el.type === 'button' && el.props['aria-label'] === 'Move Claude up',
    )[0]!;
    expect(moveClaudeUp.props.disabled).toBe(true);

    const moveCodexUp = findElements(
      tree,
      (el) => el.type === 'button' && el.props['aria-label'] === 'Move Codex up',
    )[0]!;
    expect(moveCodexUp.props.disabled).toBe(false);
    (moveCodexUp.props.onClick as () => void)();
    expect(onChange).toHaveBeenLastCalledWith({
      ...DEFAULT_USAGE_PREFS,
      order: ['codex', 'claude', 'antigravity', 'opencode-go'],
    });

    const moveCodexDown = findElements(
      tree,
      (el) => el.type === 'button' && el.props['aria-label'] === 'Move Codex down',
    )[0]!;
    (moveCodexDown.props.onClick as () => void)();
    expect(onChange).toHaveBeenLastCalledWith({
      ...DEFAULT_USAGE_PREFS,
      order: ['claude', 'antigravity', 'codex', 'opencode-go'],
    });

    const moveLastDown = findElements(
      tree,
      (el) => el.type === 'button' && el.props['aria-label'] === 'Move OpenCode Go down',
    )[0]!;
    expect(moveLastDown.props.disabled).toBe(true);
  });
});
