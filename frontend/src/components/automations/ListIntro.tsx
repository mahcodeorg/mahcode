// Automations list intro: subtitle, "How automations work" cards, and the
// summary stats row.

import { clsx } from 'clsx';
import { CalendarClock, ChevronDown, MessageSquare, PanelsTopLeft, Timer } from 'lucide-react';
import { useState, type ReactNode } from 'react';
import type { Automation } from '../../api/automationTypes';
import { automationStats, introExpanded, statChips } from '../../lib/automations/overview';

const INTRO_KEY = 'mahcode.automations.intro.v1';

export const INTRO_SUBTITLE = 'Run prompts on a schedule. Each run starts a new session in its project with full tools.';

function readChoice(): boolean | null {
  try {
    const value = localStorage.getItem(INTRO_KEY);
    return value === null ? null : value === '1';
  } catch {
    return null;
  }
}

function writeChoice(open: boolean) {
  try {
    localStorage.setItem(INTRO_KEY, open ? '1' : '0');
  } catch {
    // Storage unavailable: the choice lasts for this view only.
  }
}

const POINTS: { icon: ReactNode; title: string; body: string }[] = [
  {
    icon: <CalendarClock className="h-4 w-4" />,
    title: 'Schedules',
    body: 'Cron expressions, fixed intervals, or a single time, each evaluated in its own time zone.',
  },
  {
    icon: <PanelsTopLeft className="h-4 w-4" />,
    title: 'Runs',
    body: 'Every run is a new session in the project, listed in the sidebar with a clock badge.',
  },
  {
    icon: <Timer className="h-4 w-4" />,
    title: 'Auto-delete',
    body: 'Optionally remove run sessions after a period without activity to keep projects tidy.',
  },
];

/** Subtitle plus the explainer, expanded in the empty state. */
export function ListIntro({ count }: { count: number }) {
  const [choice, setChoice] = useState<boolean | null>(readChoice);
  const open = introExpanded(count, choice);
  const toggle = () => {
    writeChoice(!open);
    setChoice(!open);
  };
  return (
    <div className="space-y-3">
      <p className="text-[13px] leading-relaxed text-muted">{INTRO_SUBTITLE}</p>
      {count > 0 && (
        <button
          type="button"
          onClick={toggle}
          aria-expanded={open}
          aria-controls="automations-how"
          className="-ml-1.5 inline-flex min-h-[32px] items-center gap-1 rounded-md px-1.5 text-[12.5px] text-faint transition-colors hover:bg-raised hover:text-fg"
        >
          <ChevronDown className={clsx('h-3.5 w-3.5 transition-transform', !open && '-rotate-90')} aria-hidden />
          How automations work
        </button>
      )}
      {open && <HowItWorks />}
    </div>
  );
}

function HowItWorks() {
  return (
    <div id="automations-how" className="overflow-hidden rounded-xl border border-border bg-surface">
      <ul className="grid divide-y divide-border sm:grid-cols-3 sm:divide-x sm:divide-y-0">
        {POINTS.map((point) => (
          <li key={point.title} className="flex gap-3 px-4 py-3 sm:flex-col sm:gap-2">
            <span className="mt-0.5 flex h-7 w-7 shrink-0 items-center justify-center rounded-md bg-raised text-muted sm:mt-0" aria-hidden>
              {point.icon}
            </span>
            <span className="min-w-0">
              <span className="block text-[13px] font-medium">{point.title}</span>
              <span className="mt-0.5 block text-[12.5px] leading-relaxed text-muted">{point.body}</span>
            </span>
          </li>
        ))}
      </ul>
      <p className="flex items-start gap-2 border-t border-border bg-raised/40 px-4 py-2.5 text-[12.5px] text-muted">
        <MessageSquare className="mt-0.5 h-3.5 w-3.5 shrink-0 text-faint" aria-hidden />
        <span>
          You can also ask in chat, e.g. <span className="text-fg/90">“create an automation that triages new issues every weekday at 9”</span>, or use
          the automation tools over MCP.
        </span>
      </p>
    </div>
  );
}

/** Small muted summary chips above the list. */
export function StatsRow({ automations, now }: { automations: Automation[]; now: number }) {
  const chips = statChips(automationStats(automations, now), now);
  return (
    <ul className="flex flex-wrap gap-1.5" aria-label="Summary">
      {chips.map((chip) => (
        <li
          key={chip.key}
          className={clsx(
            'inline-flex h-6 items-center rounded-md border px-2 text-[12px] tabular-nums',
            chip.tone === 'danger' ? 'border-danger/30 bg-danger/5 text-danger [&>span]:text-danger' : 'border-border text-muted',
          )}
        >
          {chip.valueFirst ? (
            <>
              <span className="mr-1 font-medium text-fg/90">{chip.value}</span>
              {chip.label}
            </>
          ) : (
            <>
              {chip.label}
              <span className="ml-1 font-medium text-fg/90">{chip.value}</span>
            </>
          )}
        </li>
      ))}
    </ul>
  );
}
