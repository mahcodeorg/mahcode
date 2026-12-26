import { clsx } from 'clsx';
import {
  Clock,
  Cpu,
  FileText,
  Gauge,
  GitBranch,
  Minimize2,
  SlidersHorizontal,
  Sparkles,
} from 'lucide-react';
import type { CSSProperties } from 'react';
import { SECTION_LABEL } from '../../api/utilityModels';
import type { BotView } from '../../api/bots';
import { formatTokenCount } from '../bots/botVisuals';
import { shortModelName } from './ModelPicker';

function staggerStyle(index: number): CSSProperties {
  return { '--stagger-index': index } as CSSProperties;
}

/**
 * Visual timeline infographic explaining 1h idle auto-compact (prompt cache saver).
 */
export function IdleAutoCompactInfographic({
  enabled,
  index = 0,
}: {
  enabled?: boolean | null;
  index?: number;
}) {
  const steps = [
    { label: 'Active', sub: 'Warm cache', dotClass: 'bg-success' },
    { label: '1h idle', sub: 'No messages', dotClass: 'bg-warn' },
    { label: 'Expires', sub: 'Cache cold', dotClass: 'bg-attention' },
    { label: 'Compact', sub: 'Auto summary', dotClass: 'bg-accent' },
    { label: 'Fresh', sub: 'Fewer tokens', dotClass: 'bg-success' },
  ] as const;

  return (
    <section
      style={staggerStyle(index)}
      aria-label="1 hour idle auto-compact timeline"
      className="empty-stagger-item flex flex-col justify-between rounded-xl border border-border bg-surface p-3.5 text-left"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 text-[12px] font-medium text-fg">
          <Clock className="h-3.5 w-3.5 text-accent" aria-hidden />
          <span>1h Idle Auto-Compact</span>
        </div>
        {enabled === true ? (
          <span className="inline-flex items-center rounded-full border border-success/35 bg-success/10 px-2 py-0.5 text-[10px] font-medium text-success">
            Enabled
          </span>
        ) : enabled === false ? (
          <span className="inline-flex items-center rounded-full border border-border bg-raised px-2 py-0.5 text-[10px] font-medium text-faint">
            Off · in bot settings
          </span>
        ) : (
          <span className="inline-flex items-center rounded-full border border-accent/30 bg-accent/10 px-2 py-0.5 text-[10px] font-medium text-accent">
            Cache saver
          </span>
        )}
      </div>

      <div className="relative mt-3.5">
        <svg
          viewBox="0 0 360 12"
          preserveAspectRatio="none"
          aria-hidden="true"
          className="pointer-events-none absolute left-[8%] right-[8%] top-[5px] h-3 w-[84%]"
        >
          <line
            x1="0"
            y1="6"
            x2="360"
            y2="6"
            stroke="rgb(var(--border))"
            strokeWidth="1.5"
          />
          <line
            x1="0"
            y1="6"
            x2="360"
            y2="6"
            stroke="rgb(var(--accent))"
            strokeOpacity="0.65"
            strokeWidth="1.5"
            className="empty-flow-line"
          />
        </svg>

        <div className="relative grid grid-cols-5 gap-1">
          {steps.map((step) => (
            <div key={step.label} className="flex flex-col items-center text-center">
              <span
                aria-hidden
                className={clsx(
                  'h-2.5 w-2.5 rounded-full ring-2 ring-surface',
                  step.dotClass,
                )}
              />
              <span className="mt-1.5 text-[10px] font-medium leading-tight text-fg">
                {step.label}
              </span>
              <span className="mt-0.5 hidden text-[9.5px] leading-tight text-faint sm:block">
                {step.sub}
              </span>
            </div>
          ))}
        </div>
      </div>

      <p className="mt-3 text-[11px] leading-snug text-muted">
        Avoids reloading an expired prompt cache in full by compacting once after an hour idle.
      </p>
    </section>
  );
}

/**
 * Horizontal context gauge showing fill toward the bot's compaction threshold.
 */
export function CompactionThresholdInfographic({
  autoCompactTokens,
  keepRecentTurns,
  index = 0,
}: {
  autoCompactTokens?: number | null;
  keepRecentTurns?: number | null;
  index?: number;
}) {
  const hasThreshold = autoCompactTokens != null && autoCompactTokens > 0;
  const thresholdLabel = hasThreshold ? formatTokenCount(autoCompactTokens) : 'Auto';
  const turnsLabel =
    keepRecentTurns != null && keepRecentTurns > 0
      ? `Keeps last ${keepRecentTurns} ${keepRecentTurns === 1 ? 'turn' : 'turns'}`
      : 'Keeps recent turns verbatim';

  return (
    <section
      style={staggerStyle(index)}
      aria-label="Compaction threshold gauge"
      className="empty-stagger-item flex flex-col justify-between rounded-xl border border-border bg-surface p-3.5 text-left"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 text-[12px] font-medium text-fg">
          <Gauge className="h-3.5 w-3.5 text-accent" aria-hidden />
          <span>Compaction Threshold</span>
        </div>
        <span className="rounded-md border border-border bg-raised px-1.5 py-0.5 font-mono text-[10.5px] font-semibold tabular-nums text-fg">
          {thresholdLabel}
        </span>
      </div>

      <div className="mt-3.5 space-y-2">
        <div className="relative h-5 w-full overflow-hidden rounded-md border border-border/80 bg-raised/70">
          {/* Filling context bar toward threshold */}
          <div
            aria-hidden
            className="empty-gauge-shimmer relative h-full w-[78%] rounded-r-sm bg-accent/25"
          />
          {/* Compacted smaller footprint overlay */}
          <div
            aria-hidden
            className="absolute inset-y-0 left-0 w-[22%] rounded-r-sm bg-success/45"
          />
          {/* Threshold marker line */}
          <div
            aria-hidden
            className="absolute inset-y-0 left-[78%] w-0.5 bg-accent"
          />
          <span className="sr-only">
            Context fills toward {thresholdLabel} tokens and compacts down cleanly.
          </span>
        </div>

        <div className="flex items-center justify-between text-[10px] text-faint">
          <span className="inline-flex items-center gap-1">
            <span className="h-1.5 w-1.5 rounded-full bg-success" aria-hidden />
            Compacted
          </span>
          <span className="inline-flex items-center gap-1 font-medium text-fg/80">
            <Minimize2 className="h-2.5 w-2.5 text-accent" aria-hidden />
            Limit: <span className="font-mono tabular-nums">{thresholdLabel}</span>
          </span>
        </div>
      </div>

      <p className="mt-3 text-[11px] leading-snug text-muted">
        {turnsLabel} while summarizing older history into a smaller, cleaner context.
      </p>
    </section>
  );
}

/**
 * Compact card summarizing customizable bot prompt, compactor prompt, and model setup.
 */
export function BotSetupSummaryCard({
  bot,
  model,
  onOpenCompactorSettings,
  index = 0,
}: {
  bot: BotView;
  model?: string | null;
  onOpenCompactorSettings?: () => void;
  index?: number;
}) {
  const hasInstructions = Boolean(bot.instructions?.trim());
  const hasCompactorPrompt = Boolean(bot.compactor_prompt?.trim());
  const compactorModelLabel = bot.compactor_model
    ? shortModelName(bot.compactor_model, [])
    : `${SECTION_LABEL[bot.utility ?? 'general']} utility model`;
  const activeModel = model ?? bot.selected_model;
  const subAgentModelLabel = activeModel ? shortModelName(activeModel, []) : 'Configurable per task';

  return (
    <section
      style={staggerStyle(index)}
      aria-label="Prompt and sub-agent model setup"
      className="empty-stagger-item rounded-xl border border-border bg-surface p-3.5 text-left"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 text-[12px] font-medium text-fg">
          <SlidersHorizontal className="h-3.5 w-3.5 text-accent" aria-hidden />
          <span>Prompt &amp; Model Setup</span>
        </div>
        {onOpenCompactorSettings ? (
          <button
            type="button"
            onClick={onOpenCompactorSettings}
            className="inline-flex items-center gap-1 rounded-md border border-border bg-raised px-2 py-1 text-[11px] font-medium text-fg transition-colors hover:border-accent/50 hover:text-accent"
          >
            <SlidersHorizontal className="h-3 w-3" aria-hidden />
            Utility model settings
          </button>
        ) : (
          <span className="text-[10px] text-faint">Editable in bot overview</span>
        )}
      </div>

      <div className="mt-3 grid grid-cols-1 gap-2 sm:grid-cols-3">
        <div className="rounded-lg border border-border/70 bg-raised/45 px-2.5 py-2">
          <div className="flex items-center gap-1.5 text-[11px] font-medium text-fg">
            <FileText className="h-3 w-3 text-muted" aria-hidden />
            <span>Bot prompt</span>
          </div>
          <p className="mt-1 truncate text-[10.5px] text-muted">
            {hasInstructions ? 'Custom instructions set' : 'Default role instructions'}
          </p>
        </div>

        <div className="rounded-lg border border-border/70 bg-raised/45 px-2.5 py-2">
          <div className="flex items-center gap-1.5 text-[11px] font-medium text-fg">
            <Sparkles className="h-3 w-3 text-muted" aria-hidden />
            <span>Compactor</span>
          </div>
          <p className="mt-1 truncate text-[10.5px] text-muted" title={compactorModelLabel}>
            {compactorModelLabel}
            {hasCompactorPrompt ? ' · custom prompt' : ''}
            {bot.context_enabled ? ' · keeps Bot Context' : ''}
          </p>
        </div>

        <div className="rounded-lg border border-border/70 bg-raised/45 px-2.5 py-2">
          <div className="flex items-center gap-1.5 text-[11px] font-medium text-fg">
            <Cpu className="h-3 w-3 text-muted" aria-hidden />
            <span>Sub-agent model</span>
          </div>
          <p className="mt-1 truncate text-[10.5px] text-muted" title={subAgentModelLabel}>
            {subAgentModelLabel}
          </p>
        </div>
      </div>
    </section>
  );
}

/**
 * Compact, simplified capability strip with micro-infographics for regular (non-bot) sessions.
 */
export function RegularCapabilityStrip() {
  return (
    <div
      style={staggerStyle(1)}
      aria-label="Session capabilities"
      className="empty-stagger-item mt-6 grid w-full max-w-xl grid-cols-1 gap-2.5 sm:grid-cols-2"
    >
      <section
        aria-label="Parallel worktrees and sessions"
        className="flex flex-col justify-between rounded-xl border border-border bg-surface p-3.5 text-left"
      >
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-1.5 text-[12px] font-medium text-fg">
            <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md bg-accent/10 text-accent">
              <GitBranch className="h-3.5 w-3.5" aria-hidden />
            </span>
            <span>Parallel worktrees</span>
          </div>
          <span className="rounded-full border border-border bg-raised px-1.5 py-0.5 text-[9.5px] font-medium text-faint">
            Isolated
          </span>
        </div>

        <div className="mt-3 rounded-lg border border-border/70 bg-raised/50 px-2.5 py-2">
          <svg
            viewBox="0 0 220 44"
            aria-hidden="true"
            className="h-10 w-full overflow-visible"
          >
            {/* Base trunk line */}
            <line
              x1="14"
              y1="22"
              x2="206"
              y2="22"
              stroke="rgb(var(--border))"
              strokeWidth="2"
              strokeLinecap="round"
            />
            {/* Upper branch path */}
            <path
              d="M 52 22 C 74 22, 76 8, 102 8 L 166 8 C 184 8, 188 22, 206 22"
              fill="none"
              stroke="rgb(var(--accent))"
              strokeOpacity="0.35"
              strokeWidth="2"
              strokeLinecap="round"
            />
            <path
              d="M 52 22 C 74 22, 76 8, 102 8 L 166 8"
              fill="none"
              stroke="rgb(var(--accent))"
              strokeWidth="2"
              strokeLinecap="round"
              className="empty-flow-line"
            />
            {/* Lower branch path */}
            <path
              d="M 52 22 C 74 22, 76 36, 102 36 L 154 36"
              fill="none"
              stroke="rgb(var(--success))"
              strokeOpacity="0.4"
              strokeWidth="2"
              strokeLinecap="round"
            />
            {/* Nodes */}
            <circle cx="18" cy="22" r="4" fill="rgb(var(--fg))" fillOpacity="0.45" />
            <circle cx="52" cy="22" r="4.5" fill="rgb(var(--accent))" />
            <circle cx="118" cy="8" r="3.5" fill="rgb(var(--accent))" />
            <circle cx="166" cy="8" r="4" fill="rgb(var(--accent))" />
            <circle cx="112" cy="36" r="3.5" fill="rgb(var(--success))" />
            <circle cx="154" cy="36" r="4" fill="rgb(var(--success))" />
            <circle cx="204" cy="22" r="4" fill="rgb(var(--fg))" fillOpacity="0.55" />
            {/* Tiny branch labels */}
            <text
              x="126"
              y="11"
              fill="rgb(var(--muted))"
              fontSize="8"
              fontFamily="ui-monospace, SFMono-Regular, Menlo, monospace"
            >
              wt-a
            </text>
            <text
              x="120"
              y="39"
              fill="rgb(var(--muted))"
              fontSize="8"
              fontFamily="ui-monospace, SFMono-Regular, Menlo, monospace"
            >
              wt-b
            </text>
          </svg>
        </div>

        <p className="mt-2.5 text-[11px] leading-snug text-muted">
          Run isolated sessions and git worktrees side by side without conflicts.
        </p>
      </section>

      <section
        aria-label="Smart auto-compaction"
        className="flex flex-col justify-between rounded-xl border border-border bg-surface p-3.5 text-left"
      >
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-1.5 text-[12px] font-medium text-fg">
            <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md bg-accent/10 text-accent">
              <Gauge className="h-3.5 w-3.5" aria-hidden />
            </span>
            <span>Smart auto-compaction</span>
          </div>
          <span className="rounded-full border border-success/35 bg-success/10 px-1.5 py-0.5 text-[9.5px] font-medium text-success">
            Lean
          </span>
        </div>

        <div className="mt-3 rounded-lg border border-border/70 bg-raised/50 px-2.5 py-2.5">
          <div className="relative h-4 w-full overflow-hidden rounded-md border border-border/80 bg-surface">
            <div
              aria-hidden
              className="empty-gauge-shimmer relative h-full w-[76%] rounded-r-sm bg-accent/20"
            />
            <div
              aria-hidden
              className="absolute inset-y-0 left-0 w-[26%] rounded-r-sm bg-success/50"
            />
            <div
              aria-hidden
              className="absolute inset-y-0 left-[76%] w-0.5 bg-accent"
            />
          </div>
          <svg
            viewBox="0 0 220 16"
            aria-hidden="true"
            className="mt-1.5 h-3.5 w-full"
          >
            <line
              x1="4"
              y1="8"
              x2="56"
              y2="8"
              stroke="rgb(var(--success))"
              strokeWidth="1.5"
              strokeLinecap="round"
            />
            <circle cx="56" cy="8" r="2.5" fill="rgb(var(--success))" />
            <line
              x1="62"
              y1="8"
              x2="164"
              y2="8"
              stroke="rgb(var(--accent))"
              strokeOpacity="0.65"
              strokeWidth="1.5"
              className="empty-flow-line"
            />
            <line
              x1="168"
              y1="2"
              x2="168"
              y2="14"
              stroke="rgb(var(--accent))"
              strokeWidth="1.5"
              strokeLinecap="round"
            />
            <text
              x="174"
              y="11"
              fill="rgb(var(--faint))"
              fontSize="8.5"
              fontFamily="ui-monospace, SFMono-Regular, Menlo, monospace"
            >
              trim
            </text>
          </svg>
        </div>

        <p className="mt-2.5 text-[11px] leading-snug text-muted">
          Keeps recent turns intact while summarizing older history automatically.
        </p>
      </section>
    </div>
  );
}
