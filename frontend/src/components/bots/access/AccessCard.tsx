// A bot asking for a folder: what it wants and why, the three answers, and
// afterwards a calm line saying what was decided.

import { clsx } from 'clsx';
import { Ban, Check, Clock, Eye, FolderOpen, Loader2 } from 'lucide-react';
import { useId } from 'react';
import type { AccessAnswer, AccessRequest, AccessStatus } from '../../../api/access';
import { BotAvatar } from '../BotAvatar';
import { FolderPath } from './FolderPath';

export interface AccessBot {
  name: string;
  icon: string;
}

const OUTCOME: Record<Exclude<AccessStatus, 'pending'>, { label: string; Icon: typeof Check; tone: string }> = {
  allowed: { label: 'Allowed', Icon: Check, tone: 'text-success' },
  read_only: { label: 'Allowed: read only', Icon: Eye, tone: 'text-success' },
  denied: { label: 'Denied', Icon: Ban, tone: 'text-muted' },
  expired: { label: 'Not answered in time', Icon: Clock, tone: 'text-muted' },
  cancelled: { label: 'Not given: the folder changed', Icon: Ban, tone: 'text-muted' },
};

const BUTTON =
  'inline-flex min-h-[36px] touch:min-h-[44px] flex-1 items-center justify-center gap-1.5 whitespace-nowrap rounded-lg px-3 text-[13px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent focus-visible:ring-offset-2 focus-visible:ring-offset-[rgb(var(--canvas))] disabled:opacity-50';

export function AccessCard({
  bot,
  request,
  busy = false,
  error = null,
  onAnswer,
}: {
  bot: AccessBot;
  request: AccessRequest;
  busy?: boolean;
  error?: string | null;
  onAnswer?: (answer: AccessAnswer) => void;
}) {
  const title = useId();
  const asked = request.write ? 'Read and change' : 'Read only';
  if (request.status !== 'pending') {
    const { label, Icon, tone } = OUTCOME[request.status];
    return (
      <section
        aria-labelledby={title}
        data-access-status={request.status}
        className="flex w-full max-w-xl items-start gap-2.5 rounded-xl border border-border/60 bg-fg/[0.025] px-3 py-2.5"
      >
        <span className={clsx('mt-0.5 shrink-0', tone)}>
          <Icon className="h-4 w-4" aria-hidden />
        </span>
        <span className="min-w-0 flex-1">
          <span id={title} className={clsx('block text-[12.5px] font-medium', tone)}>
            {label}
          </span>
          <FolderPath path={request.path} />
        </span>
      </section>
    );
  }
  return (
    <section
      aria-labelledby={title}
      data-access-status="pending"
      className="w-full max-w-xl space-y-3 rounded-2xl border border-accent/35 bg-[rgb(var(--canvas))] p-3.5 shadow-[0_1px_2px_rgb(0_0_0/0.06),0_8px_24px_-16px_rgb(var(--accent)/0.55)]"
    >
      <header className="flex items-center gap-2.5">
        <BotAvatar icon={bot.icon} sizeClass="h-9 w-9" roundedClass="rounded-xl" animate={false} />
        <h3 id={title} className="min-w-0 flex-1 text-[13.5px] leading-snug text-fg [overflow-wrap:anywhere]">
          <span className="font-semibold">{bot.name}</span> asks to use a folder
        </h3>
      </header>
      <div className="flex items-start gap-2.5 rounded-xl bg-fg/[0.04] px-3 py-2.5">
        <FolderOpen className="mt-0.5 h-4 w-4 shrink-0 text-accent" aria-hidden />
        <div className="min-w-0 flex-1 space-y-1.5">
          <FolderPath path={request.path} />
          <span className="inline-flex rounded-full bg-accent/10 px-2 py-0.5 text-[11px] font-medium text-accent">
            Wants: {asked}
          </span>
        </div>
      </div>
      {request.reason ? (
        <figure className="border-l-2 border-border pl-3">
          <figcaption className="text-[11px] font-medium text-faint">{bot.name} says</figcaption>
          <blockquote className="text-[12.5px] leading-relaxed text-muted [overflow-wrap:anywhere]">
            {request.reason}
          </blockquote>
        </figure>
      ) : (
        <p className="text-[11.5px] text-faint">Its reason is hidden while the chat is private.</p>
      )}
      {onAnswer ? (
        <div className="flex flex-wrap gap-2" role="group" aria-label={`Answer ${bot.name}`}>
          <button
            type="button"
            disabled={busy}
            onClick={() => onAnswer('allow')}
            className={clsx(BUTTON, 'bg-accent text-accent-fg hover:bg-accent/90')}
          >
            {busy ? <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden /> : null}
            Allow
          </button>
          {request.write ? (
            <button
              type="button"
              disabled={busy}
              onClick={() => onAnswer('read_only')}
              className={clsx(BUTTON, 'border border-border text-fg hover:bg-fg/[0.06]')}
            >
              Read only
            </button>
          ) : null}
          <button
            type="button"
            disabled={busy}
            onClick={() => onAnswer('deny')}
            className={clsx(BUTTON, 'border border-border text-muted hover:bg-danger/10 hover:text-danger')}
          >
            Deny
          </button>
        </div>
      ) : null}
      {error ? (
        <p role="alert" className="text-[11.5px] text-danger">
          {error}
        </p>
      ) : null}
    </section>
  );
}
