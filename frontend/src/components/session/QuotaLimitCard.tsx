import { clsx } from 'clsx';
import { ChevronDown, Clock } from 'lucide-react';
import { useState } from 'react';
import type { QuotaBlockInfo } from '../../api/types';
import {
  formatQuotaBadgeLabel,
  formatQuotaCountdown,
  formatQuotaLocalTime,
} from '../../lib/quotaLimitCard';

export interface QuotaLimitCardProps {
  info: QuotaBlockInfo;
  nowMs?: number;
  defaultExpanded?: boolean;
}

export function QuotaLimitCard({
  info,
  nowMs = Date.now(),
  defaultExpanded = false,
}: QuotaLimitCardProps) {
  const [expanded, setExpanded] = useState(defaultExpanded);
  const badgeLabel = formatQuotaBadgeLabel(info);
  const resetIso = info.resets_at ?? null;
  const resetTime = formatQuotaLocalTime(resetIso, nowMs);
  const resetCountdown = formatQuotaCountdown(resetIso, nowMs);
  const resumeTime = formatQuotaLocalTime(info.auto_resume_at ?? info.resume_at ?? info.resets_at, nowMs);
  const hasRaw = Boolean(info.raw_message?.trim());

  const scheduleLine = info.auto_resume_scheduled && resumeTime
    ? `Wake-up scheduled for ${resumeTime} — the bot will resume automatically after the quota resets.`
    : resetTime
      ? `Quota resets at ${resetTime}.`
      : 'Waiting for quota to reset.';

  const headerReset = resetTime
    ? resetCountdown
      ? `Resets ${resetTime} · ${resetCountdown}`
      : `Resets ${resetTime}`
    : null;

  return (
    <div
      data-testid="quota-limit-card"
      className="w-full overflow-hidden rounded-xl border border-warn/30 border-l-[3px] border-l-warn bg-panel text-left"
    >
      <div className="flex flex-wrap items-center justify-between gap-x-2 gap-y-1.5 border-b border-warn/20 bg-warn/[0.06] px-3 py-2">
        <span className="inline-flex shrink-0 items-center gap-1.5 rounded-full border border-warn/30 bg-warn/15 px-2 py-0.5 text-[11px] font-medium uppercase leading-4 tracking-wide text-warn">
          <Clock className="h-3.5 w-3.5 shrink-0" aria-hidden />
          {badgeLabel}
        </span>

        {headerReset && (
          <span className="shrink-0 text-[11px] tabular-nums text-muted" data-testid="quota-limit-reset">
            {headerReset}
          </span>
        )}
      </div>

      <div className="space-y-1.5 px-3.5 py-2.5 text-[13.5px] leading-[1.5]">
        <p className="font-medium text-fg" data-testid="quota-limit-schedule">
          {scheduleLine}
        </p>
        <p className="text-[12.5px] text-muted">
          You can still send follow-up messages — they&apos;ll be queued and delivered automatically when the quota resets (or switch models to continue now).
        </p>
      </div>

      {hasRaw && (
        <>
          <button
            type="button"
            onClick={() => setExpanded((prev) => !prev)}
            aria-expanded={expanded}
            className="flex w-full items-center justify-between border-t border-warn/15 bg-warn/[0.04] px-3 py-1.5 text-[11px] font-medium text-muted transition-colors hover:bg-warn/[0.1] hover:text-fg"
          >
            <span>{expanded ? 'Hide provider message' : 'Show provider message'}</span>
            <ChevronDown
              className={clsx('h-3.5 w-3.5 transition-transform', expanded && 'rotate-180')}
              aria-hidden
            />
          </button>
          {expanded && (
            <div
              data-testid="quota-limit-raw"
              className="border-t border-warn/15 bg-surface/60 px-3.5 py-2 font-mono text-[11.5px] leading-relaxed text-muted whitespace-pre-wrap break-words"
            >
              {info.raw_message}
            </div>
          )}
        </>
      )}
    </div>
  );
}
