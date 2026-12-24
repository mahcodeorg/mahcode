// The Telegram page of one personal bot's settings.

import type { ApiClient } from '../../api/http';
import { Notice, SectionHeader, SettingsGroup } from '../settings/SettingsParts';
import { Spinner } from '../ui/primitives';
import { BotPairing } from './BotPairing';
import { usePersonalTelegram } from './usePersonalTelegram';

export function PersonalTelegramPage({ api, botId }: { api: ApiClient; botId: string }) {
  const telegram = usePersonalTelegram(api);
  const { status, failure } = telegram;
  const bot = status?.bots.find((entry) => entry.bot_id === botId);
  return (
    <>
      <SectionHeader
        title="Telegram"
        description="Let one person chat with this bot from Telegram. You can read the chat here in the app."
      />
      {failure && <Notice tone="danger">{failure}</Notice>}
      {status?.error && status.error.message !== failure && <Notice tone="danger">{status.error.message}</Notice>}
      {status?.state === 'not_connected' && (
        <Notice>First connect the personal bots’ Telegram bot in Settings → Telegram.</Notice>
      )}
      {!status && !failure && <Spinner className="h-3.5 w-3.5" />}
      {status && bot && (
        <SettingsGroup title="Person">
          <div className="px-4 py-3.5 sm:px-5">
            <BotPairing bot={bot} status={status} telegram={telegram} />
          </div>
        </SettingsGroup>
      )}
    </>
  );
}
