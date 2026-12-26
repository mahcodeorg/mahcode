import { clsx } from 'clsx';
import { ArrowLeft, CalendarClock, Menu, MessageSquare, Terminal } from 'lucide-react';
import type { ReactNode } from 'react';
import type { BotView } from '../../api/bots';
import { BotAvatar } from '../bots/BotAvatar';
import { botAvatarMood } from '../bots/botVisuals';
import { EngineIcon, externalEngine } from '../ui/EngineIcon';
import { IconButton } from '../ui/primitives';
import { useOverlayEntry } from '../ui/useOverlayEntry';
import { dismissTopDialog } from '../../lib/overlayHistory';
import { Elapsed } from './Elapsed';
import type { SessionHeaderProps } from './SessionHeader';

type Phase = 'compacting' | 'waiting' | 'working' | 'idle';

/** The dot differs in fill as well as colour; the status line always names the state. */
const DOT: Record<Phase, string> = {
  idle: 'border-2 border-faint bg-panel',
  working: 'pulse-dot bg-working',
  compacting: 'pulse-dot bg-accent',
  waiting: 'bg-attention',
};

const TEXT: Record<Phase, string> = {
  idle: 'text-muted',
  working: 'text-accent',
  compacting: 'text-accent',
  waiting: 'font-medium text-working-ink',
};

function Identity({
  bot,
  phase,
  icon,
}: {
  bot: BotView | null | undefined;
  phase: Phase;
  /** Stands in for the avatar of a session without a bot. */
  icon: ReactNode;
}) {
  return (
    <span className="relative h-9 w-9 shrink-0">
      {bot ? (
        // A still frame: the mood shows the state without anything moving.
        <BotAvatar
          icon={bot.icon}
          sizeClass="h-9 w-9"
          roundedClass="rounded-xl"
          animate={false}
          idlePoses={false}
          mood={botAvatarMood(
            {
              status: phase === 'working' ? 'running' : 'idle',
              attention: phase === 'waiting' ? 'question' : null,
              unread: false,
            },
            0,
            phase === 'compacting',
          )}
        />
      ) : (
        <span className="flex h-9 w-9 items-center justify-center rounded-xl bg-fg/[0.06] text-muted">{icon}</span>
      )}
      <span
        aria-hidden
        data-status-dot={phase}
        className={clsx('absolute -bottom-0.5 -right-0.5 h-3 w-3 rounded-full ring-2 ring-panel', DOT[phase])}
      />
    </span>
  );
}

/** A secondary link in the status line, with a taller hit area than its text. */
function StatusLink({ icon, children, ...props }: {
  icon: ReactNode;
  children: ReactNode;
  title: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      className="relative z-10 flex min-w-0 items-center gap-1 text-muted before:absolute before:-inset-x-1 before:-bottom-2 before:-top-1"
      {...props}
    >
      {icon}
      <span className="truncate">{children}</span>
    </button>
  );
}

/** The phone-sized session bar: menu or back, identity and title, then 44px actions. */
export function MobileSessionHeader({
  title,
  agent,
  model,
  running,
  compacting = false,
  compactingSince = null,
  turnStartedAt,
  activeSubagents,
  asking = false,
  bot,
  telemetry,
  overview,
  onOpenOverview,
  onOpenCompaction,
  onOpenMenu,
  automation,
  ownerSession,
  terminalOpen,
  terminalCount = 0,
  onToggleTerminal,
}: SessionHeaderProps) {
  const phase: Phase = compacting
    ? 'compacting'
    : asking
      ? 'waiting'
      : running || activeSubagents > 0
        ? 'working'
        : 'idle';
  const since = phase === 'compacting' ? (compactingSince ?? turnStartedAt) : turnStartedAt;
  const engine = externalEngine(agent, model, title);
  const subagents = `${activeSubagents} subagent${activeSubagents > 1 ? 's' : ''}`;
  const back = bot ? null : ownerSession;
  // The system back button does what the arrow does, once any dialog is closed.
  useOverlayEntry(Boolean(back), () => (dismissTopDialog() ? true : back?.onOpen()), { navigation: true });

  return (
    <header className="pt-safe relative z-header shrink-0 bg-panel after:pointer-events-none after:absolute after:inset-x-0 after:top-full after:h-3 after:bg-gradient-to-b after:from-[rgb(var(--panel))] after:to-transparent after:content-['']">
      <div className="flex h-14 items-center px-1">
        {back ? (
          <IconButton label={`Back to ${back.title}`} onClick={back.onOpen} data-owner-session={back.title}>
            <ArrowLeft className="h-5 w-5" />
          </IconButton>
        ) : (
          <IconButton label="Open menu" onClick={onOpenMenu}>
            <Menu className="h-5 w-5" />
          </IconButton>
        )}
        <div className="relative flex h-11 min-w-0 flex-1 items-center gap-2.5 pl-0.5">
          <Identity
            bot={bot}
            phase={phase}
            icon={engine ? <EngineIcon engine={engine} className="h-5 w-5" /> : <MessageSquare className="h-[18px] w-[18px]" aria-hidden />}
          />
          <div className="min-w-0 flex-1">
            <h1 className="truncate text-[15px] font-semibold leading-5">{title}</h1>
            <div className="flex min-w-0 items-center gap-1.5 whitespace-nowrap text-xs leading-4">
              {phase === 'compacting' && onOpenCompaction ? (
                <button
                  type="button"
                  onClick={onOpenCompaction}
                  aria-label="Inspect live compaction"
                  title="Inspect live compaction"
                  className={clsx(
                    'relative z-10 tabular-nums hover:underline focus-visible:outline-none',
                    automation ? 'shrink-0' : 'truncate',
                    TEXT[phase],
                  )}
                >
                  <span role="status">
                    Compacting
                    {since !== null && (
                      <>
                        {' '}
                        <Elapsed since={since} />
                      </>
                    )}
                  </span>
                </button>
              ) : (
                <span
                  role="status"
                  className={clsx('tabular-nums', automation ? 'shrink-0' : 'truncate', TEXT[phase])}
                >
                  {phase === 'compacting' && 'Compacting'}
                  {phase === 'waiting' && 'Waiting for you'}
                  {phase === 'working' && 'Working'}
                  {phase === 'idle' && 'Idle'}
                  {(phase === 'working' || phase === 'compacting') && since !== null && (
                    <>
                      {' '}
                      <Elapsed since={since} />
                    </>
                  )}
                  {phase === 'working' && activeSubagents > 0 && (
                    <span title={subagents}>
                      {' · '}
                      {activeSubagents} agent{activeSubagents > 1 ? 's' : ''}
                    </span>
                  )}
                </span>
              )}
              {automation && (
                <StatusLink
                  icon={<CalendarClock className="h-3 w-3 shrink-0" aria-hidden />}
                  title="Open the automation that started this session"
                  onClick={automation.onOpen}
                >
                  Run of {automation.name}
                </StatusLink>
              )}
            </div>
          </div>
          {bot && onOpenOverview && (
            <button
              type="button"
              aria-label={`Open ${title} overview`}
              aria-haspopup="dialog"
              onClick={onOpenOverview}
              className="absolute inset-0 rounded-xl active:bg-fg/[0.06]"
            />
          )}
        </div>
        {onToggleTerminal && (
          <IconButton
            label="Toggle project terminal"
            onClick={onToggleTerminal}
            aria-pressed={terminalOpen}
            className={clsx('relative', terminalOpen && 'bg-accent/15 text-accent')}
          >
            <Terminal className="h-5 w-5" />
            {terminalCount > 0 && (
              <span className="absolute right-1 top-1 flex h-4 min-w-4 items-center justify-center rounded-full bg-raised px-1 text-[10px] font-semibold leading-none text-fg ring-2 ring-panel">
                {terminalCount}
              </span>
            )}
          </IconButton>
        )}
        {overview}
        {telemetry}
      </div>
    </header>
  );
}
