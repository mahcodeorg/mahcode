import { CalendarClock, GitBranch, NotebookPen } from 'lucide-react';
import type { CSSProperties } from 'react';
import type { BotView } from '../../api/bots';
import { BotAvatar } from '../bots/BotAvatar';
import { isAnimatedBotAvatar } from '../bots/botVisuals';
import { MahcodeLogo } from '../ui/MahcodeLogo';
import {
  BotSetupSummaryCard,
  CompactionThresholdInfographic,
  IdleAutoCompactInfographic,
  RegularCapabilityStrip,
} from './EmptyStateInfographics';

export interface SessionEmptyStateProps {
  title?: string;
  emptyText?: string;
  bot?: BotView | null;
  model?: string | null;
  onOpenCompactorSettings?: () => void;
}

const BOT_CAPABILITIES = [
  {
    icon: NotebookPen,
    title: 'Organization & Notes',
    description: 'Keeps project context structured and remembers durable notes across turns.',
  },
  {
    icon: CalendarClock,
    title: 'Built-in Scheduler',
    description: 'Runs scheduled pings and recurring automations on its own timeline.',
  },
  {
    icon: GitBranch,
    title: 'Sessions & Worktrees',
    description: 'Spawns separate sessions and isolated git worktrees in parallel.',
  },
] as const;

function staggerStyle(index: number): CSSProperties {
  return { '--stagger-index': index } as CSSProperties;
}

function summarizeInstructions(raw: string | null | undefined): string | null {
  if (!raw) return null;
  const cleaned = raw
    .split('\n')
    .map((line) => line.replace(/^[#>*\-\d.]+\s*/, '').trim())
    .filter(Boolean)
    .join(' ')
    .replace(/\s+/g, ' ')
    .trim();
  if (!cleaned) return null;
  return cleaned.length > 130 ? `${cleaned.slice(0, 127).trimEnd()}…` : cleaned;
}

function HintChips({ className }: { className?: string }) {
  return (
    <div className={className}>
      <span className="rounded-md border border-border bg-surface px-2 py-1 font-mono">@ file</span>
      <span className="rounded-md border border-border bg-surface px-2 py-1 font-mono">/ command</span>
    </div>
  );
}

/**
 * Empty state shown when a loaded transcript has no messages yet.
 * Renders rich bot onboarding + infographics for bot sessions, and a
 * simplified animated hero + compact capability strip for regular sessions.
 */
export function SessionEmptyState({
  title = 'Ready when you are',
  emptyText = 'Send a message to get started.',
  bot = null,
  model = null,
  onOpenCompactorSettings,
}: SessionEmptyStateProps) {
  if (bot) {
    const purpose = summarizeInstructions(bot.instructions);
    return (
      <div
        data-testid="bot-empty-state"
        className="mahcode-hero-enter flex flex-col items-center justify-center py-6 text-center sm:py-8"
      >
        <div className="relative mb-4 inline-flex items-center justify-center">
          <span
            aria-hidden="true"
            className="empty-hero-halo pointer-events-none absolute -inset-3 rounded-full bg-accent/20 blur-xl"
          />
          <BotAvatar
            icon={bot.icon}
            alt={bot.name}
            sizeClass={isAnimatedBotAvatar(bot.icon) ? 'h-24 w-24' : 'h-16 w-16'}
            roundedClass="rounded-2xl"
            className="relative shadow-sm ring-1 ring-accent/25"
          />
        </div>

        <h2 className="text-lg font-semibold tracking-tight text-fg">{bot.name}</h2>
        <p className="mt-0.5 text-sm font-medium text-muted">Ready when you are</p>
        {purpose ? (
          <p className="mt-1.5 max-w-md text-xs leading-relaxed text-faint">{purpose}</p>
        ) : (
          <p className="mt-1.5 max-w-md text-xs text-faint">{emptyText}</p>
        )}

        <div className="mt-6 grid w-full grid-cols-1 gap-2.5 sm:grid-cols-3">
          {BOT_CAPABILITIES.map((cap, idx) => {
            const Icon = cap.icon;
            return (
              <div
                key={cap.title}
                style={staggerStyle(idx)}
                className="empty-stagger-item rounded-xl border border-border bg-surface p-3 text-left"
              >
                <div className="flex items-center gap-2">
                  <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md bg-accent/10 text-accent">
                    <Icon className="h-3.5 w-3.5" aria-hidden />
                  </span>
                  <h3 className="text-[12px] font-medium text-fg">{cap.title}</h3>
                </div>
                <p className="mt-1.5 text-[11px] leading-snug text-muted">{cap.description}</p>
              </div>
            );
          })}
        </div>

        <div className="mt-2.5 grid w-full grid-cols-1 gap-2.5 md:grid-cols-2">
          <IdleAutoCompactInfographic enabled={bot.auto_compact_on_idle} index={3} />
          <CompactionThresholdInfographic
            autoCompactTokens={bot.auto_compact_tokens}
            keepRecentTurns={bot.keep_recent_turns}
            index={4}
          />
        </div>

        <div className="mt-2.5 w-full">
          <BotSetupSummaryCard
            bot={bot}
            model={model}
            onOpenCompactorSettings={onOpenCompactorSettings}
            index={5}
          />
        </div>

        <HintChips className="mt-5 flex flex-wrap items-center justify-center gap-2 text-xs text-faint" />
      </div>
    );
  }

  return (
    <div
      data-testid="regular-empty-state"
      className="mahcode-hero-enter flex flex-col items-center justify-center py-10 text-center"
    >
      <div className="relative mb-5 inline-flex items-center justify-center">
        <span
          aria-hidden="true"
          className="empty-hero-halo pointer-events-none absolute -inset-4 rounded-full bg-accent/15 blur-xl"
        />
        <MahcodeLogo size={58} className="relative" />
      </div>

      <p className="text-lg font-medium tracking-tight text-fg">{title}</p>
      <p className="mt-1.5 max-w-sm text-sm text-muted">{emptyText}</p>

      <RegularCapabilityStrip />

      <div className="mt-5 flex flex-wrap items-center justify-center gap-2 text-xs text-faint">
        <span className="mr-0.5 text-[11px] font-medium text-muted">Tools &amp; context</span>
        <HintChips className="flex flex-wrap items-center justify-center gap-1.5" />
      </div>
    </div>
  );
}
