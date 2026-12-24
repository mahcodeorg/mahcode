// Settings → Telegram, the personal bots' half.

import type { ApiClient } from '../../api/http';
import type { PersonalTelegramStatus } from '../../api/telegramPersonal';
import { BotAvatar } from '../bots/BotAvatar';
import { SettingsGroup } from '../settings/SettingsParts';
import { TelegramView, type TelegramAction } from '../settings/sections/TelegramSection';
import { BotPairing } from './BotPairing';
import { usePersonalTelegram, type PersonalTelegram } from './usePersonalTelegram';

export function PersonalBotList({ status, telegram }: { status: PersonalTelegramStatus; telegram: PersonalTelegram }) {
  return (
    <SettingsGroup title="Who can chat">
      {status.bots.length === 0 && (
        <div className="px-4 py-3.5 text-xs text-muted">No personal bots yet. Create one in the Personal tab.</div>
      )}
      {status.bots.map((bot) => (
        <div key={bot.bot_id} className="space-y-2.5 px-4 py-3.5 sm:px-5" data-testid={`pairing-${bot.bot_id}`}>
          <div className="flex items-center gap-2">
            <BotAvatar icon={bot.icon} sizeClass="h-6 w-6" roundedClass="rounded-md" alt="" />
            <span className="truncate text-[13.5px] font-medium text-fg">{bot.name}</span>
          </div>
          <BotPairing bot={bot} status={status} telegram={telegram} />
        </div>
      ))}
    </SettingsGroup>
  );
}

export function PersonalTelegramPart({ api }: { api: ApiClient }) {
  const telegram = usePersonalTelegram(api);
  const { status, failure, busy, act } = telegram;

  const onAction = (action: TelegramAction) => {
    if (action.type === 'connect') void act((client) => client.connect(action.token));
    else if (action.type === 'enable') void act((client) => client.setEnabled(action.enabled));
    else if (
      action.type === 'disconnect' &&
      window.confirm('Disconnect the personal bots’ Telegram bot? The token and every pairing are removed.')
    ) {
      void act((client) => client.disconnect());
    }
  };

  return (
    <div className="space-y-4 border-t border-border/60 pt-6">
      <TelegramView variant="personal" status={status} busy={busy} failure={failure} notice={null} onAction={onAction}>
        {status && <PersonalBotList status={status} telegram={telegram} />}
      </TelegramView>
    </div>
  );
}
