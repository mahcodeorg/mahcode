// Who one personal bot is paired with, or the way to invite them.

import { Check, Copy, ExternalLink, Share2 } from 'lucide-react';
import { useState } from 'react';
import type { PersonalTelegramBot, PersonalTelegramStatus } from '../../api/telegramPersonal';
import { copyText } from '../../lib/clipboard';
import { Button } from '../ui/primitives';
import { QrImage } from './QrImage';
import type { PersonalTelegram } from './usePersonalTelegram';

function InviteLink({ bot, invite }: { bot: string; invite: NonNullable<PersonalTelegramBot['invite']> }) {
  const [copied, setCopied] = useState(false);
  const canShare = typeof navigator !== 'undefined' && typeof navigator.share === 'function';
  const until = new Date(invite.expires_at * 1000).toLocaleDateString([], { day: 'numeric', month: 'short' });
  return (
    <div className="flex flex-col items-center gap-3 sm:flex-row sm:items-start">
      <QrImage rows={invite.qr} />
      <div className="flex w-full min-w-0 flex-col items-center gap-2.5 text-center sm:items-start sm:text-left">
        <p className="text-[12.5px] leading-snug text-muted">
          Send this link to the person, or have them scan the code. They press Start in Telegram. To use it yourself,
          open it on your phone.
        </p>
        <code aria-label="Invite link" className="w-full select-all break-all rounded-lg bg-fg/[0.05] px-2.5 py-1.5 text-[11.5px] text-fg">
          {invite.url}
        </code>
        <div className="flex flex-wrap justify-center gap-1.5 sm:justify-start">
          <Button onClick={() => void copyText(invite.url).then(setCopied)}>
            {copied ? <Check className="h-3.5 w-3.5" aria-hidden /> : <Copy className="h-3.5 w-3.5" aria-hidden />}
            {copied ? 'Copied' : 'Copy'}
          </Button>
          {canShare && (
            <Button
              onClick={() =>
                void navigator.share({ text: `Chat with ${bot} on Telegram:`, url: invite.url }).catch(() => {})
              }
            >
              <Share2 className="h-3.5 w-3.5" aria-hidden />
              Share
            </Button>
          )}
          <a
            href={invite.url}
            target="_blank"
            rel="noreferrer"
            className="inline-flex min-h-[36px] items-center gap-1.5 rounded-lg px-2.5 text-[12.5px] font-medium text-accent hover:underline"
          >
            <ExternalLink className="h-3.5 w-3.5" aria-hidden />
            Open in Telegram
          </a>
        </div>
        <div className="text-[11.5px] text-faint">Works once, until {until}.</div>
      </div>
    </div>
  );
}

export interface BotPairingProps {
  bot: PersonalTelegramBot;
  status: Pick<PersonalTelegramStatus, 'state' | 'enabled'>;
  telegram: Pick<PersonalTelegram, 'busy' | 'act'>;
}

export function BotPairing({ bot, status, telegram }: BotPairingProps) {
  const { busy, act } = telegram;
  const ready = status.state !== 'not_connected' && status.enabled;
  const { paired, invite } = bot;
  if (paired) {
    return (
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="min-w-0 text-[12.5px] text-muted">
          Paired with <span className="font-medium text-fg">{paired.name}</span>
          {paired.username ? ` (@${paired.username})` : ''}
        </span>
        <Button
          disabled={busy}
          onClick={() => {
            if (window.confirm(`Unpair ${paired.name}? They can no longer reach ${bot.name}.`)) {
              void act((client) => client.unpair(bot.bot_id));
            }
          }}
        >
          Unpair
        </Button>
      </div>
    );
  }
  return (
    <div className="space-y-3">
      {invite && <InviteLink bot={bot.name} invite={invite} />}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-[12.5px] text-muted">
          {invite ? 'Waiting for them to press Start.' : ready ? 'Nobody is paired yet.' : 'Connect and switch on the personal bots’ Telegram bot to invite.'}
        </span>
        <span className="flex gap-1.5">
          {invite && (
            <Button disabled={busy} onClick={() => void act((client) => client.cancelInvite(bot.bot_id))}>
              Cancel link
            </Button>
          )}
          <Button
            variant={invite ? 'secondary' : 'primary'}
            disabled={busy || !ready}
            onClick={() => void act((client) => client.invite(bot.bot_id))}
          >
            {invite ? 'New link' : 'Invite'}
          </Button>
        </span>
      </div>
    </div>
  );
}
