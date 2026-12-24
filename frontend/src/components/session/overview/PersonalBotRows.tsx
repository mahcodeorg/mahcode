// The personal part of the bot overview. A dedicated personal overview, if one
// is built later, plugs in here.

import { Folder, Send, ShieldCheck } from 'lucide-react';
import { PERMISSION_KEYS, type BotView } from '../../../api/bots';
import type { ApiClient } from '../../../api/http';
import { usePersonalTelegram } from '../../telegram/usePersonalTelegram';

export interface PersonalBotRowsProps {
  bot: Pick<BotView, 'folder' | 'permissions'>;
  onOpenPermissions?: () => void;
  api?: ApiClient;
  botId?: string;
  onOpenTelegram?: () => void;
}

/** Who is paired on Telegram, or a button that makes an invite link. */
function TelegramRow({ api, botId, onOpen }: { api: ApiClient; botId: string; onOpen?: () => void }) {
  const { status, busy, act } = usePersonalTelegram(api);
  const entry = status?.bots.find((bot) => bot.bot_id === botId);
  if (!status || !entry) return null;
  const ready = status.state !== 'not_connected' && status.enabled;
  const canInvite = ready && !entry.paired && !entry.invite;
  const summary = entry.paired ? entry.paired.name : entry.invite ? 'Invite sent' : ready ? '' : 'Not set up';
  return (
    <div className="flex items-center gap-2">
      <button
        type="button"
        onClick={onOpen}
        className="flex min-w-0 flex-1 items-center gap-2 rounded-md py-0.5 text-left text-[12px] text-muted transition-colors hover:bg-fg/[0.05] hover:text-fg"
      >
        <Send className="h-3.5 w-3.5 shrink-0" aria-hidden />
        <span className="flex-1">Telegram</span>
        <span className="truncate text-[11px] text-faint">{summary}</span>
      </button>
      {canInvite && (
        <button
          type="button"
          disabled={busy}
          onClick={() => void act((client) => client.invite(botId)).then(() => onOpen?.())}
          className="shrink-0 rounded-md border border-border px-2 py-0.5 text-[11px] font-medium text-muted hover:bg-fg/5 hover:text-fg disabled:opacity-50"
        >
          Invite
        </button>
      )}
    </div>
  );
}

export function PersonalBotRows({ bot, onOpenPermissions, api, botId, onOpenTelegram }: PersonalBotRowsProps) {
  const on = PERMISSION_KEYS.filter((key) => bot.permissions?.[key]).length;
  return (
    <section aria-label="Personal bot" className="space-y-1 px-2.5 py-1">
      {bot.folder ? (
        <div className="flex items-start gap-2 text-[12px]">
          <Folder className="mt-0.5 h-3.5 w-3.5 shrink-0 text-muted" aria-hidden />
          <span className="min-w-0 break-all text-muted" title="This bot's folder">
            {bot.folder}
          </span>
        </div>
      ) : null}
      <button
        type="button"
        onClick={onOpenPermissions}
        className="flex w-full items-center gap-2 rounded-md py-0.5 text-left text-[12px] text-muted transition-colors hover:bg-fg/[0.05] hover:text-fg"
      >
        <ShieldCheck className="h-3.5 w-3.5 shrink-0" aria-hidden />
        <span className="flex-1">Permissions</span>
        <span className="text-[11px] text-faint tabular-nums">
          {on} of {PERMISSION_KEYS.length} on
        </span>
      </button>
      {api && botId ? <TelegramRow api={api} botId={botId} onOpen={onOpenTelegram} /> : null}
    </section>
  );
}
