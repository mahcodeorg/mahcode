import { clsx } from 'clsx';
import { ArrowUpRight, ChevronDown } from 'lucide-react';
import { useState, type MouseEvent, type ReactNode } from 'react';
import { Markdown } from './Markdown';

export type NoticeTone = 'ping' | 'session' | 'worker';

interface ToneStyle {
  card: string;
  cardHover: string;
  header: string;
  pill: string;
  footer: string;
}

const TONE_STYLES: Record<NoticeTone, ToneStyle> = {
  ping: {
    card: 'border-unread/30 border-l-unread',
    cardHover: 'hover:border-unread/50',
    header: 'border-unread/20 bg-unread/[0.06]',
    pill: 'border-unread/30 bg-unread/15 text-unread',
    footer: 'border-unread/15 bg-unread/[0.04] hover:bg-unread/[0.1]',
  },
  session: {
    card: 'border-accent/30 border-l-accent',
    cardHover: 'hover:border-accent/50',
    header: 'border-accent/20 bg-accent/[0.06]',
    pill: 'border-accent/30 bg-accent/15 text-accent',
    footer: 'border-accent/15 bg-accent/[0.04] hover:bg-accent/[0.1]',
  },
  worker: {
    card: 'border-notice-worker/25 border-l-notice-worker/70',
    cardHover: 'hover:border-notice-worker/40',
    header: 'border-notice-worker/15 bg-notice-worker/[0.04]',
    pill: 'border-notice-worker/25 bg-notice-worker/[0.12] text-notice-worker',
    footer: 'border-notice-worker/15 bg-notice-worker/[0.03] hover:bg-notice-worker/[0.08]',
  },
};

export interface NoticeCardProps {
  testId: string;
  bodyTestId?: string;
  tone: NoticeTone;
  icon: ReactNode;
  badge: string;
  title: string;
  headerExtra?: ReactNode;
  rightExtra?: ReactNode;
  time?: string | null;
  onOpen?: () => void;
  openLabel?: string;
  body: string;
  expandLabel?: string;
  defaultExpanded?: boolean;
}

/**
 * Shared bordered notice card for non-user-typed transcript entries
 * (scheduled pings, messages from other sessions/automations, worker updates).
 */
export function NoticeCard({
  testId,
  bodyTestId,
  tone,
  icon,
  badge,
  title,
  headerExtra,
  rightExtra,
  time,
  onOpen,
  openLabel,
  body,
  expandLabel = 'Show full prompt',
  defaultExpanded = false,
}: NoticeCardProps) {
  const [expanded, setExpanded] = useState(defaultExpanded);
  const styles = TONE_STYLES[tone];
  const hasBody = body.length > 0;

  const toggle = () => {
    if (hasBody) setExpanded((prev) => !prev);
  };

  const handleCardClick = (e: MouseEvent<HTMLDivElement>) => {
    if (!hasBody) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest('a, button')) return;
    if (typeof window !== 'undefined' && window.getSelection()?.toString()) return;
    toggle();
  };

  return (
    <div
      data-testid={testId}
      onClick={handleCardClick}
      className={clsx(
        'w-full overflow-hidden rounded-xl border border-l-[3px] bg-panel text-left transition-colors',
        styles.card,
        hasBody && clsx('cursor-pointer', styles.cardHover),
      )}
    >
      <div
        className={clsx(
          'flex flex-wrap items-center justify-between gap-x-2 gap-y-1.5 border-b px-3 py-2',
          styles.header,
        )}
      >
        <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
          <span
            className={clsx(
              'inline-flex shrink-0 items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] font-medium uppercase leading-4 tracking-wide',
              styles.pill,
            )}
          >
            {icon}
            {badge}
          </span>
          <span className="min-w-0 truncate text-[13px] font-semibold text-fg" title={title}>
            {title}
          </span>
          {headerExtra}
        </div>

        <div className="flex shrink-0 items-center gap-2">
          {rightExtra}
          {time && <span className="shrink-0 text-[11px] tabular-nums text-faint">{time}</span>}
          {onOpen && (
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onOpen();
              }}
              aria-label={openLabel ?? `Open ${title}`}
              title={openLabel ?? `Open ${title}`}
              className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-faint transition-colors hover:bg-raised hover:text-fg"
            >
              <ArrowUpRight className="h-3.5 w-3.5" aria-hidden />
            </button>
          )}
        </div>
      </div>

      {hasBody && (
        <>
          <div
            data-testid={bodyTestId}
            className={clsx(
              'relative px-3.5 py-2.5 text-muted',
              !expanded && 'max-h-[100px] overflow-hidden',
            )}
          >
            <Markdown text={body} className="break-words text-[13.5px] leading-[1.55]" />
            {!expanded && (
              <div
                aria-hidden="true"
                className="pointer-events-none absolute inset-x-0 bottom-0 h-10 bg-gradient-to-t from-panel via-panel/80 to-transparent"
              />
            )}
          </div>

          <button
            type="button"
            onClick={toggle}
            aria-expanded={expanded}
            className={clsx(
              'flex w-full items-center justify-between border-t px-3 py-1.5 text-[11px] font-medium text-muted transition-colors hover:text-fg',
              styles.footer,
            )}
          >
            <span>{expanded ? 'Collapse' : expandLabel}</span>
            <ChevronDown
              className={clsx('h-3.5 w-3.5 transition-transform', expanded && 'rotate-180')}
              aria-hidden
            />
          </button>
        </>
      )}
    </div>
  );
}
