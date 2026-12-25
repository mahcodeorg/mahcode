import { useEffect, useState } from 'react';
import { setBotPrivate, type BotView } from '../../../api/bots';
import type { ApiClient } from '../../../api/http';
import { Notice, SettingRow, SettingsGroup } from '../../settings/SettingsParts';
import { Switch } from '../../ui/Switch';

/**
 * The "Private chat" switch of a personal bot. It takes effect at once, not with
 * "Save settings"; turning it off asks for the bot's name.
 */
export function PrivateChatSetting({
  api,
  botId,
  name,
  isPrivate,
  noticePending = false,
  initialConfirming = false,
}: {
  api: ApiClient;
  botId: string;
  name: string;
  isPrivate: boolean;
  noticePending?: boolean;
  initialConfirming?: boolean;
}) {
  const [state, setState] = useState({ isPrivate, noticePending });
  const [confirming, setConfirming] = useState(initialConfirming);
  const [typed, setTyped] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => setState({ isPrivate, noticePending }), [isPrivate, noticePending]);

  const apply = async (next: boolean, confirmName?: string) => {
    setBusy(true);
    setError(null);
    try {
      const view: BotView = await setBotPrivate(api.workspaceClient(), botId, next, confirmName);
      setState({ isPrivate: Boolean(view.private), noticePending: Boolean(view.private_notice_pending) });
      setConfirming(false);
      setTyped('');
    } catch (err) {
      const failure = err as Error & { detail?: string };
      setError(failure.detail ?? failure.message ?? 'Could not change private chat');
    } finally {
      setBusy(false);
    }
  };

  const matches = typed.trim() === name;

  return (
    <SettingsGroup title="Privacy">
      <SettingRow
        title="Private chat"
        hint="Hides this chat from you in the app. It is hidden, not encrypted: anyone with access to the database can still read it."
      >
        <Switch
          label="Private chat"
          checked={state.isPrivate}
          disabled={busy}
          onChange={(next) => {
            if (next) void apply(true);
            else setConfirming(true);
          }}
        />
      </SettingRow>
      {state.isPrivate && confirming && (
        <div className="space-y-2.5 px-4 py-3.5 sm:px-5">
          <p className="text-[12.5px] leading-snug text-muted">
            The paired person is told first that you can read all messages, including earlier ones, so that nobody is
            read without knowing it. If that message cannot be delivered, for example because they blocked the bot or the
            personal bots&apos; Telegram bot was disconnected or replaced, the chat stays private.
          </p>
          <label className="block text-[12.5px] text-fg">
            Type <strong>{name}</strong> to make the chat visible
            <input
              value={typed}
              onChange={(event) => setTyped(event.target.value)}
              onKeyDown={(event) => {
                if (event.key !== 'Enter') return;
                event.preventDefault();
                if (matches && !busy) void apply(false, typed.trim());
              }}
              autoComplete="off"
              autoCapitalize="off"
              spellCheck={false}
              className="mt-1.5 w-full rounded-xl bg-fg/[0.045] px-3 py-2 text-[13px] text-fg ring-1 ring-fg/[0.07] focus:outline-none focus:ring-accent/45"
            />
          </label>
          <div className="flex justify-end gap-2">
            <button
              type="button"
              disabled={busy}
              onClick={() => {
                setConfirming(false);
                setTyped('');
                setError(null);
              }}
              className="rounded-xl bg-fg/[0.05] px-3.5 py-2 text-[12.5px] font-medium text-muted hover:text-fg disabled:opacity-50"
            >
              Keep private
            </button>
            <button
              type="button"
              disabled={busy || !matches}
              onClick={() => void apply(false, typed.trim())}
              className="rounded-xl bg-danger px-3.5 py-2 text-[12.5px] font-medium text-white disabled:opacity-50"
            >
              {busy ? 'Telling them…' : 'Make visible'}
            </button>
          </div>
        </div>
      )}
      {state.isPrivate && state.noticePending && (
        <div className="px-4 py-3 text-[12.5px] text-muted sm:px-5">
          The chat is hidden. The paired person has not been told yet; mahcode keeps trying.
        </div>
      )}
      {error && (
        <div className="px-4 py-3 sm:px-5">
          <Notice tone="danger">{error}</Notice>
        </div>
      )}
    </SettingsGroup>
  );
}
