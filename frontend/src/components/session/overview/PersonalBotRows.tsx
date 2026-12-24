// The personal part of the bot overview. A dedicated personal overview, if one
// is built later, plugs in here.

import { Folder, ShieldCheck } from 'lucide-react';
import { PERMISSION_KEYS, type BotView } from '../../../api/bots';

export interface PersonalBotRowsProps {
  bot: Pick<BotView, 'folder' | 'permissions'>;
  onOpenPermissions?: () => void;
}

export function PersonalBotRows({ bot, onOpenPermissions }: PersonalBotRowsProps) {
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
    </section>
  );
}
