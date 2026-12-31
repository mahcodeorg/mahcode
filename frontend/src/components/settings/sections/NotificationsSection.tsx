// Notifications of one server on this device (phone and Mac apps).

import { useEffect, useState } from 'react';
import { ApiError } from '../../../api/errors';
import { deviceWord, macBridge } from '../../../lib/platform';
import { PUSH_KINDS, type PushKind, type PushServerStatus, type PushTestResult } from '../../../api/push';
import { pushController, usePushState } from '../../../push';
import { usePushAvailable } from '../../../push/availability';
import { OLD_SERVER_MESSAGE, type PushController, type PushSnapshot } from '../../../push/controller';
import type { ServerConfig } from '../../../store/servers';
import { Button, Spinner } from '../../ui/primitives';
import { Switch } from '../../ui/Switch';
import { Notice, SectionHeader, SettingRow, SettingsGroup } from '../SettingsParts';

const KINDS: Record<PushKind, { title: string; hint: string }> = {
  turn_finished: { title: 'Finished', hint: 'A session finished or stopped with an error.' },
  needs_input: { title: 'Questions', hint: 'A session has a question for you.' },
  permission: { title: 'Permission requests', hint: 'A session asks for permission.' },
};

/** What the daemon said about sending, or why it said nothing. */
export type ServerAnswer = PushServerStatus | 'loading' | 'too_old' | 'unreachable';

export interface NotificationsViewProps {
  serverName: string;
  snapshot: PushSnapshot;
  server: ServerAnswer;
  busy: boolean;
  /** Outcome of the last test. */
  notice: { text: string; failed: boolean } | null;
  onToggle: (enabled: boolean) => void;
  onConfigure: (patch: { kinds?: PushKind[]; includeTitle?: boolean }) => void;
  onTest: () => void;
}

/** The one sentence saying why notifications cannot arrive, if they cannot. */
export function unavailableReason(snapshot: PushSnapshot, server: ServerAnswer): string | null {
  if (snapshot.info && !snapshot.info.configured) return 'This build of the app cannot receive notifications.';
  if (snapshot.permission === 'denied') return 'Notifications for mahcode are turned off in the system settings.';
  if (server === 'too_old') return OLD_SERVER_MESSAGE;
  if (server === 'unreachable') return 'The server cannot be reached right now.';
  if (server === 'loading') return null;
  if (server.reason === 'no_relay') return 'This computer is not connected to a relay, which notifications are sent through.';
  if (server.reason === 'relay_not_configured') return 'The relay of this computer has no keys for sending notifications.';
  return server.available ? null : 'This server cannot send notifications.';
}

/** Refused once, and the system would still ask: a hint, the switch stays usable. */
export function askAgainHint({ permission, prefs }: PushSnapshot): string | null {
  if (permission !== 'ask_again') return null;
  return prefs.enabled
    ? 'Notifications are not allowed right now. Turn the switch off and on to be asked again.'
    : 'Notifications were not allowed. Turn the switch on and the system asks once more.';
}

export function testMessage({ status, reason }: PushTestResult): { text: string; failed: boolean } {
  switch (status) {
    case 'sent':
      return { text: 'Test notification sent.', failed: false };
    case 'invalid_token':
      return { text: `This ${deviceWord()}’s address was refused. Turn notifications off and on again.`, failed: true };
    case 'unconfigured':
      return { text: 'The relay of this computer has no keys for sending notifications.', failed: true };
    case 'failed':
      return { text: reason ? `The test could not be sent: ${reason}` : 'The test could not be sent.', failed: true };
  }
}

export function NotificationsView(p: NotificationsViewProps) {
  const { prefs, info, error } = p.snapshot;
  const reason = unavailableReason(p.snapshot, p.server);
  const hint = askAgainHint(p.snapshot);
  const device = deviceWord();
  const stores = device === 'Mac' ? 'Apple' : 'Apple or Google';
  const loading = info === null || p.server === 'loading';
  // Turning off always works; turning on needs everything in place.
  const locked = p.busy || (!prefs.enabled && (loading || reason !== null));
  return (
    <div className="space-y-6">
      <SectionHeader title="Notifications" description={`Alerts on this ${device} when a session on ${p.serverName} finishes or needs you.`} />
      {reason && <Notice>{reason}</Notice>}
      {!reason && hint && <Notice>{hint}</Notice>}
      {!reason && prefs.enabled && error && <Notice tone="danger">{`Not registered yet: ${error}`}</Notice>}
      {p.notice && <Notice tone={p.notice.failed ? 'danger' : 'muted'}>{p.notice.text}</Notice>}

      <SettingsGroup title="This server">
        <SettingRow title="Notifications" hint={`Send alerts from ${p.serverName} to this ${device}.`}>
          {loading && <Spinner className="h-3.5 w-3.5" />}
          <Switch label="Notifications" checked={prefs.enabled} disabled={locked} onChange={p.onToggle} />
        </SettingRow>
      </SettingsGroup>

      {prefs.enabled && (
        <>
          <SettingsGroup title="Notify about">
            {PUSH_KINDS.map((kind) => (
              <SettingRow key={kind} title={KINDS[kind].title} hint={KINDS[kind].hint}>
                <Switch
                  label={KINDS[kind].title}
                  checked={prefs.kinds.includes(kind)}
                  onChange={(on) =>
                    p.onConfigure({ kinds: PUSH_KINDS.filter((k) => (k === kind ? on : prefs.kinds.includes(k))) })
                  }
                />
              </SettingRow>
            ))}
          </SettingsGroup>
          <SettingsGroup title="Content">
            <SettingRow
              title="Show the session title"
              hint={`The title then passes through the relay and ${stores}. Message text is never sent.`}
            >
              <Switch label="Show the session title" checked={prefs.includeTitle} onChange={(includeTitle) => p.onConfigure({ includeTitle })} />
            </SettingRow>
            <SettingRow title="Check that it works">
              <Button disabled={p.busy || !prefs.deviceId || reason !== null} onClick={p.onTest}>
                Send a test
              </Button>
            </SettingRow>
          </SettingsGroup>
        </>
      )}
    </div>
  );
}

function Loaded({ push, server }: { push: PushController; server: ServerConfig }) {
  usePushState(push);
  const [answer, setAnswer] = useState<ServerAnswer>('loading');
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<NotificationsViewProps['notice']>(null);

  useEffect(() => {
    let cancelled = false;
    const read = () => {
      if (document.visibilityState === 'hidden') return;
      void push.refresh();
      push.status(server).then(
        (status) => !cancelled && setAnswer(status),
        (error) => !cancelled && setAnswer(error instanceof ApiError && error.status === 404 ? 'too_old' : 'unreachable'),
      );
    };
    read();
    document.addEventListener('visibilitychange', read);
    const mac = macBridge() !== null;
    if (mac) window.addEventListener('focus', read);
    return () => {
      cancelled = true;
      document.removeEventListener('visibilitychange', read);
      if (mac) window.removeEventListener('focus', read);
    };
  }, [push, server]);

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setNotice(null);
    try {
      await action();
    } catch (error) {
      setNotice({ text: (error as Error).message, failed: true });
    } finally {
      setBusy(false);
    }
  };

  return (
    <NotificationsView
      serverName={server.name}
      snapshot={push.snapshot(server.id)}
      server={answer}
      busy={busy}
      notice={notice}
      onToggle={(on) => void run(() => (on ? push.enable(server.id) : push.disable(server.id)))}
      onConfigure={(patch) => void push.configure(server.id, patch)}
      onTest={() => void run(async () => setNotice(testMessage(await push.test(server))))}
    />
  );
}

export function NotificationsSection({ server }: { server: ServerConfig }) {
  usePushAvailable();
  const push = pushController();
  if (!push) return <Notice>Notifications are available in the phone and Mac apps.</Notice>;
  return <Loaded key={server.id} push={push} server={server} />;
}
