import { ExternalLink } from 'lucide-react';
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { ApiError } from '../../../api/errors';
import type { ApiClient } from '../../../api/http';
import { telegramApi, type TelegramStatus } from '../../../api/telegram';
import { Button, Spinner, inputClass } from '../../ui/primitives';
import { Switch } from '../../ui/Switch';
import { QrImage } from '../../telegram/QrImage';
import { PersonalTelegramPart } from '../../telegram/PersonalTelegramPart';
import { VoiceMessagesLine } from '../../telegram/VoiceMessagesLine';
import { Notice, SectionHeader, SettingRow, SettingsGroup } from '../SettingsParts';

export { QrImage };

export type TelegramAction =
  | { type: 'connect'; token: string }
  | { type: 'disconnect' }
  | { type: 'renew' }
  | { type: 'unlink'; userId: string }
  | { type: 'test' }
  | { type: 'enable'; enabled: boolean };

/** How often the status is re-read: quickly while something is about to change. */
export function pollInterval(state: TelegramStatus['state'] | undefined): number {
  return state === 'linked' ? 10_000 : 2_000;
}

const problemText = (problem: unknown) =>
  (problem instanceof ApiError && problem.detail) || (problem as Error).message;

function TokenForm({ busy, label, onSubmit }: { busy: boolean; label: string; onSubmit: (token: string) => void }) {
  const [token, setToken] = useState('');
  return (
    <form
      className="flex flex-col gap-2.5 px-4 py-3.5 sm:flex-row sm:px-5"
      onSubmit={(event) => {
        event.preventDefault();
        if (token.trim()) onSubmit(token.trim());
      }}
    >
      <input
        type="password"
        aria-label="Bot token"
        placeholder="Paste the bot token"
        autoComplete="off"
        spellCheck={false}
        value={token}
        onChange={(event) => setToken(event.target.value)}
        className={inputClass}
      />
      <Button type="submit" variant="primary" className="shrink-0" disabled={busy || !token.trim()}>
        {busy && <Spinner />}
        {label}
      </Button>
    </form>
  );
}

const STEPS = [
  'Open @BotFather in Telegram.',
  'Send /newbot.',
  'Choose a name, then a username ending in “bot”.',
  'Copy the token it sends you and paste it below.',
];

function LinkGroup({ status, busy, onAction }: { status: TelegramStatus; busy: boolean; onAction: (a: TelegramAction) => void }) {
  // The daemon drops an expired code, and the status is re-read every 2 s.
  const link = status.link;
  return (
    <SettingsGroup title="Link your account">
      {!status.can_manage ? (
        <div className="px-4 py-3.5 text-xs text-muted">
          To link an account, open these settings on the computer running mahcode or over a direct connection.
        </div>
      ) : !status.enabled ? (
        <div className="px-4 py-3.5 text-xs text-muted">Switch the bot on to link an account.</div>
      ) : (
        <div className="flex flex-col items-center gap-4 px-4 py-4 sm:flex-row sm:items-start sm:px-5">
          {link && <QrImage rows={link.qr} />}
          <div className="flex min-w-0 flex-col items-center gap-3 text-center sm:items-start sm:text-left">
            <p className="text-[12.5px] leading-snug text-muted">
              {link
                ? 'Open the bot on this device, or scan the code with your phone, then press Start.'
                : 'The linking code has expired or was not created yet.'}
            </p>
            {link && (
              <a
                href={link.url}
                target="_blank"
                rel="noreferrer"
                className="inline-flex min-h-[44px] items-center justify-center gap-2 rounded-lg bg-accent px-4 text-sm font-medium text-accent-fg hover:bg-accent/90"
              >
                <ExternalLink className="h-4 w-4" aria-hidden />
                Open in Telegram
              </a>
            )}
            {link && (
              <div className="text-[11.5px] text-faint">
                Works once, until {new Date(link.expires_at * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}
              </div>
            )}
            <Button disabled={busy} onClick={() => onAction({ type: 'renew' })}>
              New code
            </Button>
          </div>
        </div>
      )}
    </SettingsGroup>
  );
}

export interface TelegramViewProps {
  status: TelegramStatus | null;
  busy: boolean;
  /** Failure of the last request made from this page. */
  failure: string | null;
  notice: string | null;
  onAction: (action: TelegramAction) => void;
  /** Which of the two Telegram bots this is; the system bot by default. */
  variant?: 'system' | 'personal';
  /** Shown above the Remove group. */
  children?: ReactNode;
}

const PARTS = {
  system: { title: 'System bot', description: 'Your own Telegram bot, in front of your mahcode Project Bots.' },
  personal: {
    title: 'Personal bots',
    description: 'A second Telegram bot, shared by your personal bots. Each invited person reaches only their own.',
  },
};

export function PartHeader({ variant }: { variant: 'system' | 'personal' }) {
  const { title, description } = PARTS[variant];
  return (
    <header className="px-1">
      <h3 className="text-[16px] font-semibold tracking-tight text-fg">{title}</h3>
      <p className="mt-0.5 text-[12.5px] leading-relaxed text-muted">{description}</p>
    </header>
  );
}

export function TelegramView({ status, busy, failure, notice, onAction, variant = 'system', children }: TelegramViewProps) {
  const header = <PartHeader variant={variant} />;
  const system = variant === 'system';
  if (!status) {
    return (
      <div className="space-y-6">
        {header}
        {failure ? (
          <Notice tone="danger">{failure}</Notice>
        ) : (
          <div className="flex items-center gap-2 text-xs text-muted">
            <Spinner className="h-3.5 w-3.5" /> Loading…
          </div>
        )}
      </div>
    );
  }
  const { state, bot, accounts, error, can_manage: canManage } = status;
  return (
    <div className="space-y-4">
      {header}
      {failure && <Notice tone="danger">{failure}</Notice>}
      {error && error.message !== failure && <Notice tone="danger">{error.message}</Notice>}
      {notice && <Notice>{notice}</Notice>}

      {state === 'not_connected' && (
        <SettingsGroup title="Connect a bot">
          <div className="px-4 py-3.5 sm:px-5">
            <ol className="list-decimal space-y-1 pl-4 text-[13px] text-muted">
              {STEPS.map((step) => (
                <li key={step}>{step}</li>
              ))}
            </ol>
            <a
              href="https://t.me/BotFather"
              target="_blank"
              rel="noreferrer"
              className="mt-3 inline-flex min-h-[36px] items-center gap-1.5 text-[13px] font-medium text-accent hover:underline"
            >
              Open @BotFather
              <ExternalLink className="h-3.5 w-3.5" aria-hidden />
            </a>
          </div>
          {canManage ? (
            <TokenForm busy={busy} label="Connect" onSubmit={(token) => onAction({ type: 'connect', token })} />
          ) : (
            <div className="px-4 py-3.5 text-xs text-muted">
              For safety the token cannot be set over the relay. Connect on the computer running mahcode or over a direct connection.
            </div>
          )}
        </SettingsGroup>
      )}

      {bot && state !== 'not_connected' && (
        <SettingsGroup title="Bot">
          <SettingRow title={bot.name} hint={`@${bot.username}`}>
            {state === 'connecting' ? (
              <span className="flex items-center gap-2 text-xs text-muted">
                <Spinner className="h-3.5 w-3.5" /> Connecting to Telegram…
              </span>
            ) : (
              <span className="text-xs text-muted">
                {!status.enabled ? 'Switched off' : state === 'error' ? 'Not receiving' : 'Connected'}
              </span>
            )}
          </SettingRow>
          <SettingRow title="Bot switched on" hint="When off, mahcode neither reads nor sends Telegram messages.">
            <Switch
              label="Telegram bot switched on"
              checked={status.enabled}
              disabled={busy || (!canManage && !status.enabled)}
              onChange={(enabled) => onAction({ type: 'enable', enabled })}
            />
          </SettingRow>
          {error?.code === 'token_rejected' && canManage && (
            <TokenForm busy={busy} label="Replace token" onSubmit={(token) => onAction({ type: 'connect', token })} />
          )}
        </SettingsGroup>
      )}

      {system && bot && state !== 'not_connected' && accounts.length === 0 && state !== 'connecting' && (
        <LinkGroup status={status} busy={busy} onAction={onAction} />
      )}

      {accounts.length > 0 && (
        <SettingsGroup title="Linked account">
          {accounts.map((account) => (
            <SettingRow key={account.user_id} title={account.name} hint={account.username ? `@${account.username}` : `Telegram id ${account.user_id}`}>
              <Button disabled={busy} onClick={() => onAction({ type: 'unlink', userId: account.user_id })}>
                Unlink
              </Button>
            </SettingRow>
          ))}
          <SettingRow title="Check the connection">
            <Button disabled={busy || !status.enabled} onClick={() => onAction({ type: 'test' })}>
              Send test message
            </Button>
          </SettingRow>
        </SettingsGroup>
      )}

      {children}

      {bot && state !== 'not_connected' && canManage && (
        <SettingsGroup title="Remove">
          <SettingRow title="Disconnect" hint={system ? 'Removes the token and every linked account from this computer.' : 'Removes the token, every pairing and every invitation.'}>
            <Button variant="danger" disabled={busy} onClick={() => onAction({ type: 'disconnect' })}>
              Disconnect
            </Button>
          </SettingRow>
        </SettingsGroup>
      )}
    </div>
  );
}

export function TelegramSection({ api }: { api?: ApiClient }) {
  const [status, setStatus] = useState<TelegramStatus | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // Bumped by actions so a status read started earlier cannot overwrite them.
  const version = useRef(0);

  const refresh = useCallback(async () => {
    if (!api) return;
    const started = version.current;
    try {
      const next = await telegramApi(api).status();
      if (started !== version.current) return;
      setStatus(next);
    } catch (problem) {
      if (started === version.current) setFailure(problemText(problem));
    }
  }, [api]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const interval = pollInterval(status?.state);
  useEffect(() => {
    const timer = setInterval(() => void refresh(), interval);
    return () => clearInterval(timer);
  }, [refresh, interval]);

  const onAction = async (action: TelegramAction) => {
    if (!api) return;
    if (action.type === 'disconnect' && !window.confirm('Disconnect Telegram? The bot token and linked accounts are removed from this computer.')) return;
    if (action.type === 'unlink' && !window.confirm('Unlink this Telegram account? It can no longer use the bot.')) return;
    const client = telegramApi(api);
    version.current += 1;
    setBusy(true);
    setFailure(null);
    setNotice(null);
    try {
      const next = await (action.type === 'connect'
        ? client.connect(action.token)
        : action.type === 'disconnect'
          ? client.disconnect()
          : action.type === 'renew'
            ? client.renewCode()
            : action.type === 'unlink'
              ? client.unlink(action.userId)
              : action.type === 'test'
                ? client.test()
                : client.setEnabled(action.enabled));
      version.current += 1;
      setStatus(next);
      if (action.type === 'test') setNotice('Test message sent.');
    } catch (problem) {
      version.current += 1;
      setFailure(problemText(problem));
      void refresh();
    } finally {
      setBusy(false);
    }
  };

  if (!api) return <Notice>Connect to a server to set up Telegram.</Notice>;
  return (
    <div className="space-y-8">
      <SectionHeader title="Telegram" description="Chat with your bots from Telegram." />
      <TelegramView status={status} busy={busy} failure={failure} notice={notice} onAction={(action) => void onAction(action)} />
      <PersonalTelegramPart api={api} />
      <VoiceMessagesLine api={api} />
    </div>
  );
}
