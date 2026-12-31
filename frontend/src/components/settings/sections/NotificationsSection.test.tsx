import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { PushSnapshot } from '../../../push/controller';
import { DEFAULT_PUSH_PREFS } from '../../../push/store';
import { platformNav } from '../settingsNav';
import { NotificationsView, unavailableReason, type ServerAnswer } from './NotificationsSection';

const snapshot = (extra: Partial<PushSnapshot> = {}): PushSnapshot => ({
  prefs: DEFAULT_PUSH_PREFS,
  info: { configured: true, environment: 'production', appId: 'app' },
  permission: 'prompt',
  error: null,
  ...extra,
});
const ready = { available: true, reason: null };

function render(state: PushSnapshot, server: ServerAnswer) {
  const nothing = () => undefined;
  return renderToStaticMarkup(
    <NotificationsView serverName="Studio" snapshot={state} server={server} busy={false} notice={null} onToggle={nothing} onConfigure={nothing} onTest={nothing} />,
  );
}

describe('notification settings', () => {
  it('says in one sentence why notifications cannot arrive', () => {
    const cases: [PushSnapshot, ServerAnswer, RegExp][] = [
      [snapshot({ info: { configured: false, environment: 'production', appId: '' } }), ready, /This build/],
      [snapshot({ permission: 'denied' }), ready, /system settings/],
      [snapshot(), { available: false, reason: 'no_relay' }, /not connected to a relay/],
      [snapshot(), { available: false, reason: 'relay_not_configured' }, /no keys/],
      [snapshot(), 'too_old', /too old for notifications/],
      [snapshot(), 'unreachable', /cannot be reached/],
    ];
    for (const [state, server, expected] of cases) {
      expect(unavailableReason(state, server)).toMatch(expected);
      expect(render(state, server)).toContain('disabled=""');
    }
    expect(unavailableReason(snapshot(), ready)).toBeNull();
    expect(render(snapshot(), ready)).not.toContain('disabled=""');
  });

  it('shows the choices once on, and can be turned off whatever is wrong', () => {
    const on = snapshot({ prefs: { ...DEFAULT_PUSH_PREFS, enabled: true, deviceId: 'd' }, permission: 'denied' });
    const html = render(on, ready);
    for (const label of ['Finished', 'Questions', 'Permission requests', 'Show the session title', 'Send a test']) {
      expect(html).toContain(label);
    }
    expect(html).toMatch(/aria-checked="true" aria-label="Notifications" title="Notifications" class/);
    expect(render(snapshot(), ready)).not.toContain('Send a test');
  });

  it('keeps the switch usable while the system would still ask', () => {
    const off = snapshot({ permission: 'ask_again' });
    expect(unavailableReason(off, ready)).toBeNull();
    const html = render(off, ready);
    expect(html).not.toContain('disabled=""');
    expect(html).toContain('asks once more');
    const on = snapshot({ permission: 'ask_again', prefs: { ...DEFAULT_PUSH_PREFS, enabled: true } });
    expect(render(on, ready)).toContain('off and on');
  });

  it('is listed in the phone apps only', () => {
    const ids = (phone: boolean) => platformNav(phone).flatMap((g) => g.sections.map((s) => s.id));
    expect(ids(true)).toContain('notifications');
    expect(ids(false)).not.toContain('notifications');
  });
});
