import { clsx } from 'clsx';
import { ChevronRight, CircleCheck, CircleDashed, Clock, Loader2, Mailbox, RefreshCw, TriangleAlert, type LucideIcon } from 'lucide-react';
import { useEffect } from 'react';
import type { ApiClient } from '../../../api/http';
import type { Mailbox as MailboxData } from '../../../api/mailbox';
import type { MahcodeSocket } from '../../../api/ws';
import { relativeTime } from '../../../lib/format';
import { useNow } from '../../../lib/useNow';
import { useMailboxInfo } from './useMailboxInfo';

/** How long a "Check now" result replaces the status line. */
const RESULT_MS = 5_000;

interface Status {
  Icon: LucideIcon;
  iconClass: string;
  textClass: string;
  /** Said to screen readers where only the icon shows it. */
  label?: string;
  text: string;
  /** The long form, for the tooltip. */
  detail?: string;
  /** Name the last incoming change after the text. */
  showChange: boolean;
}

function statusOf(mailbox: MailboxData, checking: boolean, now: number): Status {
  const ago = mailbox.last_checked_at ? relativeTime(new Date(mailbox.last_checked_at).toISOString(), now) : null;
  if (checking) {
    return { Icon: Loader2, iconClass: 'animate-spin text-accent', textClass: 'text-muted', text: 'Checking now…', showChange: true };
  }
  if (mailbox.last_error) {
    const text = `${ago ? `Failed ${ago}` : 'Failing'}: ${mailbox.last_error}`;
    return { Icon: TriangleAlert, iconClass: 'text-danger', textClass: 'text-danger', text, showChange: false };
  }
  if (mailbox.waiting) {
    const text = ago ? `Waiting for bot · checked ${ago}` : 'Waiting for bot';
    return { Icon: Clock, iconClass: 'text-warn', textClass: 'text-warn', text, detail: 'New entries are waiting for the bot to be free', showChange: true };
  }
  if (!ago) {
    return { Icon: CircleDashed, iconClass: 'text-faint', textClass: 'text-faint', text: 'Not checked yet', showChange: true };
  }
  return { Icon: CircleCheck, iconClass: 'text-success', textClass: 'text-muted', label: 'Working.', text: `Checked ${ago}`, showChange: true };
}

/** "15:20" today, "Dec 22, 15:20" before. */
function changeTime(at: number, now: number): string {
  const date = new Date(at);
  const time = date.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });
  if (date.toDateString() === new Date(now).toDateString()) return time;
  return `${date.toLocaleDateString(undefined, { month: 'short', day: 'numeric' })}, ${time}`;
}

/** The bot's agent mailbox in the overview; nothing while it is off. */
export function MailboxRow({
  api,
  socket,
  botId,
  onOpen,
}: {
  api: ApiClient;
  socket?: MahcodeSocket;
  botId: string;
  /** Opens Bot settings on the Agent mailbox tab. */
  onOpen?: () => void;
}) {
  const { info, checking, checkNow, checkResult, clearCheckResult } = useMailboxInfo(api, socket, botId);
  const now = useNow();

  useEffect(() => {
    if (!checkResult) return;
    const timer = setTimeout(clearCheckResult, RESULT_MS);
    return () => clearTimeout(timer);
  }, [checkResult, clearCheckResult]);

  const mailbox = info?.mailbox;
  if (!mailbox?.enabled) return null;

  const status = statusOf(mailbox, checking, now);
  const change = mailbox.last_change;
  const changedAt = change ? changeTime(change.at, now) : '';
  // A failed check is what the status already says.
  const result = !checking && checkResult && (checkResult.requestFailed || !checkResult.failed) ? checkResult : null;
  const full = [
    mailbox.file,
    status.text,
    status.detail ?? null,
    change ? `Last from ${change.author}, ${changedAt}` : null,
  ]
    .filter(Boolean)
    .join('\n');

  return (
    <>
      <section aria-label="Agent mailbox" className="flex items-start gap-1 px-2 py-1">
        <button
          type="button"
          onClick={onOpen}
          title={result?.text ?? full}
          className="group min-w-0 flex-1 rounded-md px-1 py-1 text-left transition-colors hover:bg-fg/[0.05] focus-visible:bg-fg/[0.07] focus-visible:outline-none"
        >
          <span className="flex items-center gap-2">
            <Mailbox className="h-3.5 w-3.5 shrink-0 text-muted transition-colors group-hover:text-fg" aria-hidden />
            <span className="shrink-0 text-[11px] font-semibold uppercase tracking-wider text-faint transition-colors group-hover:text-fg">
              Agent mailbox
            </span>
            <span className="min-w-0 truncate font-mono text-[10.5px] text-faint">{mailbox.file}</span>
            <ChevronRight
              className="h-3.5 w-3.5 shrink-0 text-faint opacity-0 transition-opacity group-hover:opacity-100 group-focus-visible:opacity-100"
              aria-hidden
            />
          </span>
          <span className="mt-0.5 flex h-4 items-center gap-2 text-[11px] leading-4">
            <span className="flex w-3.5 shrink-0 justify-center">
              {result ? (
                result.failed ? (
                  <TriangleAlert className="h-3 w-3 text-danger" aria-hidden />
                ) : (
                  <CircleCheck className="h-3 w-3 text-accent" aria-hidden />
                )
              ) : (
                <status.Icon className={clsx('h-3 w-3', status.iconClass)} aria-hidden />
              )}
            </span>
            {result ? (
              <span className={clsx('min-w-0 truncate', result.failed ? 'text-danger' : 'text-fg')}>{result.text}</span>
            ) : (
              <span className={clsx('min-w-0 truncate tabular-nums', status.textClass)}>
                {status.label && <span className="sr-only">{status.label} </span>}
                {status.text}
                {status.showChange && change && (
                  <span className="text-faint">
                    {' · Last from '}
                    {/* Bounded, so a long name leaves room for the time. */}
                    <span className={clsx(change.author.length > 12 && 'inline-block max-w-[12ch] truncate align-bottom')}>{change.author}</span>, {changedAt}
                  </span>
                )}
              </span>
            )}
          </span>
        </button>
        <span role="status" className="sr-only">
          {result?.text}
        </span>
        <button
          type="button"
          onClick={() => void checkNow()}
          disabled={checking}
          aria-label="Check mailbox now"
          title="Check now"
          className="mt-0.5 inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-faint transition-colors hover:bg-fg/[0.07] hover:text-fg focus-visible:bg-fg/[0.07] focus-visible:outline-none disabled:hover:bg-transparent touch:h-9 touch:w-9"
        >
          {checking ? <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden /> : <RefreshCw className="h-3.5 w-3.5" aria-hidden />}
        </button>
      </section>
      <div className="mx-2.5 my-1 h-px bg-border/60" />
    </>
  );
}
