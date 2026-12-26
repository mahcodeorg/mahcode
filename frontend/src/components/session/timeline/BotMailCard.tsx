import { clsx } from 'clsx';
import { ArrowUpRight, Bot, ChevronDown, Mail, MailOpen, Reply, Send } from 'lucide-react';
import { useId, useLayoutEffect, useRef, useState, type MouseEvent } from 'react';
import { BotAvatar } from '../../bots/BotAvatar';
import { Markdown } from '../Markdown';
import type { BotMail } from './botMail';
import type { SentState } from './sentMail';

/** About three lines of the letter; `max-h-[66px]` below is the same height. */
export const CLOSED_BODY_PX = 66;

const POSTMARK: Record<SentState, string> = {
  sending: 'Sending…',
  sent: 'Sent',
  failed: 'Not delivered',
  unconfirmed: 'Not confirmed',
};
const FADE = 'linear-gradient(to bottom, #000 40%, transparent)';

export interface BotMailCardProps {
  mail: Pick<BotMail, 'name' | 'avatar' | 'body' | 'keepLineBreaks'>;
  /** Set for mail this chat's bot sent; `mail` then names the recipient. */
  sent?: { state: SentState; error?: string; reply: boolean };
  time?: string;
  /** Opens the sender's chat. */
  onOpen?: () => void;
}

/**
 * A message from or to another bot, as a tinted mail card. A letter longer than about
 * three lines is clamped and opens on a click; a short one is simply there.
 */
export function BotMailCard({ mail, sent, time, onOpen }: BotMailCardProps) {
  const [open, setOpen] = useState(false);
  const [long, setLong] = useState(false);
  const letter = useRef<HTMLDivElement>(null);
  const letterId = useId();

  // Width, fonts and images all change how tall the letter is.
  useLayoutEffect(() => {
    const node = letter.current;
    if (!node) return;
    const measure = () => setLong(node.offsetHeight > CLOSED_BODY_PX);
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  }, []);

  const clamped = long && !open;
  const direction = sent ? 'to' : 'from';
  const postmark = sent && POSTMARK[sent.state];
  const failed = sent?.state === 'failed';
  const label = [`Message ${direction} ${mail.name}`, time, postmark?.toLowerCase()].filter(Boolean).join(', ');
  const toggle = () => setOpen((value) => !value);

  const onCardClick = (event: MouseEvent<HTMLElement>) => {
    const target = event.target as Element;
    // Portals (an image lightbox) bubble here without being inside the card.
    if (!long || !event.currentTarget.contains(target) || target.closest('a, button')) return;
    if (window.getSelection()?.toString()) return;
    toggle();
  };

  const Envelope = sent ? Send : open ? MailOpen : Mail;
  const tint = failed ? 'text-danger' : sent ? 'text-unread' : 'text-accent';
  const heading = (
    <>
      <Envelope className={clsx('h-4 w-4 shrink-0', tint)} aria-hidden />
      <span className="flex h-8 w-8 shrink-0 items-center justify-center" aria-hidden>
        {mail.avatar ? (
          <BotAvatar icon={mail.avatar} sizeClass="h-full w-full" roundedClass="rounded-md" animate={false} />
        ) : (
          <Bot className="h-5 w-5 text-muted" />
        )}
      </span>
      <span className="min-w-0 flex-1 leading-tight">
        <span className="block truncate text-[13px] text-muted" title={mail.name}>
          {direction === 'to' ? 'To' : 'From'} <span className="font-semibold text-fg">{mail.name}</span>
        </span>
        {(time || sent) && (
          <span className="mt-0.5 flex flex-wrap items-center gap-x-2 text-[11px] leading-4 tabular-nums text-faint">
            {time && <span>{time}</span>}
            {postmark && (
              <span className={clsx('inline-flex items-center gap-1', failed && 'rounded bg-danger/15 px-1.5 font-semibold text-danger')}>
                {sent.state === 'sending' && <span className="spinner-ring h-2 w-2" aria-hidden />}
                {postmark}
              </span>
            )}
            {sent?.reply && (
              <span className="inline-flex items-center gap-0.5">
                <Reply className="h-3 w-3" aria-hidden />
                Reply
              </span>
            )}
          </span>
        )}
      </span>
      {long && (
        <span className="flex h-7 w-5 shrink-0 items-center justify-center" aria-hidden>
          <ChevronDown className={clsx('h-4 w-4 text-faint motion-safe:transition-transform', open && 'rotate-180')} />
        </span>
      )}
    </>
  );
  const headingClass = clsx(
    'flex min-h-[44px] min-w-0 flex-1 items-center gap-2 pl-3 pt-1 text-left',
    onOpen ? 'pr-1' : 'pr-3',
  );

  return (
    <article
      data-testid={sent ? 'sent-mail-card' : 'bot-mail-card'}
      aria-label={label}
      onClick={onCardClick}
      className={clsx(
        'w-full overflow-hidden rounded-lg border shadow-sm',
        // Sends of one step follow each other with no other gap.
        sent && 'my-1',
        failed ? 'border-danger/50 bg-danger/[0.06]' : sent ? 'border-unread/40 bg-unread/[0.06]' : 'border-accent/40 bg-accent/[0.06]',
        long && 'cursor-pointer transition-colors',
        long && (failed ? 'hover:border-danger/80' : sent ? 'hover:border-unread/70' : 'hover:border-accent/70'),
      )}
    >
      <header className="flex items-center">
        {long ? (
          <button
            type="button"
            onClick={toggle}
            aria-expanded={open}
            aria-controls={letterId}
            aria-label={`${label}, ${open ? 'expanded' : 'collapsed'}`}
            className={clsx(headingClass, 'rounded-sm focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent')}
          >
            {heading}
          </button>
        ) : (
          <div className={headingClass}>{heading}</div>
        )}
        {onOpen && (
          <button
            type="button"
            onClick={onOpen}
            aria-label={`Open ${mail.name}`}
            title={`Open ${mail.name}`}
            className="mr-1.5 mt-1 flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-faint transition-colors hover:bg-raised hover:text-fg touch:h-11 touch:w-11"
          >
            <ArrowUpRight className="h-4 w-4" aria-hidden />
          </button>
        )}
      </header>
      {sent?.error && (
        <p role="alert" className="break-words px-3 pt-1.5 text-[12px] leading-snug text-danger">
          {sent.error}
        </p>
      )}
      <div className="px-3 pb-2.5 pt-1.5">
        <div
          id={letterId}
          data-clamped={clamped || undefined}
          // Links hidden by the clamp must not take focus or swallow the opening click.
          inert={clamped}
          className={clsx('overflow-hidden', !open && 'max-h-[66px]')}
          style={clamped ? { maskImage: FADE, WebkitMaskImage: FADE } : undefined}
        >
          <div ref={letter} className="flow-root">
            <Markdown
              text={mail.body}
              className={clsx('break-words text-[13.5px] leading-[21px] text-fg', mail.keepLineBreaks && '[&_p]:whitespace-pre-line')}
            />
          </div>
        </div>
      </div>
    </article>
  );
}
