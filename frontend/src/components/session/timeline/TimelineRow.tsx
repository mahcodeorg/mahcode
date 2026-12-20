import { clsx } from 'clsx';
import { ArrowUpRight, Bot, ChevronDown, MessageSquare } from 'lucide-react';
import { useState, type ReactNode } from 'react';

export interface TimelineRowProps {
  /** 16px left icon slot. */
  icon: ReactNode;
  /** Optional inline badge/icon right after the 16px slot. */
  badge?: ReactNode;
  /** Optional faint prefix before the title (e.g. "Started worker", "Task from coordinator"). */
  prefix?: string;
  /** Primary row label. */
  title: string;
  /** Optional truncated secondary text. */
  subtitle?: string;
  /** Optional right-aligned metadata (e.g. "3:02 PM", status/elapsed). */
  meta?: ReactNode;
  /** Opens the linked session/worker; renders ↗ when paired with expandable body or makes row clickable. */
  onOpen?: () => void;
  openLabel?: string;
  openHasPopup?: boolean;
  /** Optional expandable body; when provided, renders ⌄ in the 20px right slot. */
  children?: ReactNode;
  defaultOpen?: boolean;
  /** Highlight states for active/failed rows. */
  tone?: 'default' | 'running' | 'failed';
  'aria-label'?: string;
  'data-testid'?: string;
}

/**
 * 28px timeline-row primitive (§6.4): rounded-md, hover bg, 16px left icon slot,
 * 20px right chevron/arrow slot, optional meta, and optional inline expandable body.
 */
export function TimelineRow({
  icon,
  badge,
  prefix,
  title,
  subtitle,
  meta,
  onOpen,
  openLabel = 'Open',
  openHasPopup = false,
  children,
  defaultOpen = false,
  tone = 'default',
  'aria-label': ariaLabel,
  'data-testid': testId,
}: TimelineRowProps) {
  const [open, setOpen] = useState(defaultOpen);
  const expandable = children !== undefined && children !== null && children !== false;
  const running = tone === 'running';
  const failed = tone === 'failed';

  const rowClasses = clsx(
    'group relative flex min-h-[28px] w-full max-w-full items-center gap-2 overflow-hidden rounded-md border px-2 py-0.5 text-left text-[13px] transition-colors',
    running
      ? 'subagent-working border-accent/25 bg-accent/[0.04]'
      : failed
        ? 'border-danger/25 hover:bg-raised/60'
        : 'border-transparent hover:bg-raised/60',
  );

  const labelContent = (
    <>
      <span className="flex h-4 w-4 shrink-0 items-center justify-center">{icon}</span>
      {badge && <span className="flex shrink-0 items-center">{badge}</span>}
      {prefix && <span className="shrink-0 text-faint">{prefix}</span>}
      <span
        className={clsx(
          'shrink-0 font-medium',
          running ? 'shimmer-text' : failed ? 'text-danger' : 'text-fg/90',
        )}
      >
        {title}
      </span>
      {subtitle && <span className="min-w-0 flex-1 truncate text-xs text-muted">{subtitle}</span>}
      {!subtitle && <span className="flex-1" />}
    </>
  );

  return (
    <div data-testid={testId}>
      <div className={rowClasses}>
        {onOpen && !expandable ? (
          <button
            type="button"
            onClick={onOpen}
            aria-haspopup={openHasPopup ? 'dialog' : undefined}
            aria-label={ariaLabel}
            className="flex min-w-0 flex-1 items-center gap-2 text-left"
          >
            {labelContent}
          </button>
        ) : expandable && !onOpen ? (
          <button
            type="button"
            onClick={() => setOpen((v) => !v)}
            aria-expanded={open}
            aria-label={ariaLabel}
            className="flex min-w-0 flex-1 items-center gap-2 text-left"
          >
            {labelContent}
          </button>
        ) : (
          <div className="flex min-w-0 flex-1 items-center gap-2">{labelContent}</div>
        )}

        {onOpen && expandable && (
          <button
            type="button"
            onClick={onOpen}
            aria-label={openLabel}
            title={openLabel}
            aria-haspopup={openHasPopup ? 'dialog' : undefined}
            className="flex h-5 w-5 shrink-0 items-center justify-center rounded text-faint transition-colors hover:bg-raised hover:text-fg"
          >
            <ArrowUpRight className="h-3.5 w-3.5" aria-hidden />
          </button>
        )}

        {meta && (
          <span className="shrink-0 text-[11px] tabular-nums text-faint">{meta}</span>
        )}

        {expandable ? (
          <button
            type="button"
            onClick={() => setOpen((v) => !v)}
            aria-expanded={open}
            aria-label={open ? 'Collapse details' : 'Expand details'}
            className="flex h-5 w-5 shrink-0 items-center justify-center rounded text-faint transition-colors hover:text-fg"
          >
            <ChevronDown
              className={clsx('h-3.5 w-3.5 transition-transform', open && 'rotate-180')}
              aria-hidden
            />
          </button>
        ) : onOpen ? (
          <span className="flex h-5 w-5 shrink-0 items-center justify-center text-faint group-hover:text-muted">
            <ArrowUpRight className="h-3.5 w-3.5" aria-hidden />
          </span>
        ) : null}
      </div>

      {expandable && open && (
        <div className="mb-2 ml-4 mr-2 mt-1 space-y-2 border-l-2 border-border pl-3 text-xs text-muted">
          {children}
        </div>
      )}
    </div>
  );
}

export interface OriginMessageRowProps {
  kind: 'task' | 'message' | 'update';
  originTitle: string;
  originSessionId?: string;
  summary?: string;
  body?: string;
  time?: string;
  onOpen?: () => void;
  defaultOpen?: boolean;
}

/**
 * Worker-side agent-to-agent row (§6.4):
 * - `"Task from coordinator"` for initial delegated task
 * - `"Message from <title>"` / `"Update from <title>"` for later traffic
 * Rendered when `messages.origin_session_id` (P7-U2) is available.
 */
export function OriginMessageRow({
  kind,
  originTitle,
  originSessionId,
  summary,
  body,
  time,
  onOpen,
  defaultOpen = false,
}: OriginMessageRowProps) {
  const prefix =
    kind === 'task'
      ? 'Task from coordinator'
      : kind === 'update'
        ? `Update from ${originTitle}`
        : `Message from ${originTitle}`;
  const title = kind === 'task' ? (summary ?? originTitle) : (summary ?? '');
  const Icon = kind === 'task' ? Bot : MessageSquare;

  return (
    <TimelineRow
      data-testid="origin-message-row"
      icon={<Icon className="h-3.5 w-3.5 text-muted" aria-hidden />}
      prefix={title ? prefix : undefined}
      title={title || prefix}
      meta={time}
      onOpen={onOpen}
      openLabel={originSessionId ? `Open ${originTitle}` : 'Open origin session'}
      defaultOpen={defaultOpen}
    >
      {body ? <p className="whitespace-pre-wrap break-words py-1 text-fg/90">{body}</p> : undefined}
    </TimelineRow>
  );
}
