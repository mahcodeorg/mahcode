import { clsx } from 'clsx';
import { ArrowLeft, CalendarClock, Folder, Menu, PanelLeftOpen, Square, Terminal } from 'lucide-react';
import type { ReactNode } from 'react';
import type { BotView } from '../../api/bots';
import type { ConnectionState } from '../../api/ws';
import { DESKTOP_QUERY, useMediaQuery } from '../../workspace/useMediaQuery';
import { EngineIcon, externalEngine } from '../ui/EngineIcon';
import { IconButton } from '../ui/primitives';
import { Elapsed } from './Elapsed';
import { MobileSessionHeader } from './MobileSessionHeader';

export interface AutomationLink {
  name: string;
  onOpen: () => void;
}

export interface OwnerSessionLink {
  title: string;
  botIcon?: string | null;
  isBot?: boolean;
  onOpen: () => void;
}

function projectBasename(path: string): string {
  const trimmed = path.replace(/[\\/]+$/, '');
  if (!trimmed) return path;
  const parts = trimmed.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

export interface SessionHeaderProps {
  title: string;
  agent?: string | null;
  running: boolean;
  compacting?: boolean;
  compactingSince?: number | null;
  turnStartedAt: number | null;
  activeSubagents: number;
  /** Context meter chip that opens the telemetry panel. */
  telemetry?: ReactNode;
  /** Session overview button (narrow layouts; wide ones float the card instead). */
  overview?: ReactNode;
  model?: string | null;
  projectPath?: string | null;
  serverName?: string | null;
  connection?: ConnectionState;
  onStop: () => void;
  onOpenMenu: () => void;
  onExpandSidebar?: () => void;
  /** Set for sessions created by an automation run: "Run of <name>", links back. */
  automation?: AutomationLink | null;
  /** Set for attached sessions whose owner session is known: "Back to <title>", links back. */
  ownerSession?: OwnerSessionLink | null;
  terminalOpen?: boolean;
  terminalCount?: number;
  onToggleTerminal?: () => void;
  /** A permission or question is waiting for the person. */
  asking?: boolean;
  /** Set for a bot's own chat: phones show its avatar. */
  bot?: BotView | null;
  /** Phones: tapping a bot's avatar or title. */
  onOpenOverview?: () => void;
  /** Opens the live compaction inspector when the compacting badge is clicked. */
  onOpenCompaction?: () => void;
}

export function SessionHeader(props: SessionHeaderProps) {
  const desktop = useMediaQuery(DESKTOP_QUERY);
  return desktop ? <DesktopSessionHeader {...props} /> : <MobileSessionHeader {...props} />;
}

function DesktopSessionHeader({
  title,
  running,
  compacting = false,
  compactingSince = null,
  turnStartedAt,
  activeSubagents,
  telemetry,
  overview,
  model,
  projectPath,
  serverName,
  connection,
  onStop,
  onOpenMenu,
  onExpandSidebar,
  automation,
  ownerSession,
  agent,
  terminalOpen,
  terminalCount = 0,
  onToggleTerminal,
  onOpenCompaction,
}: SessionHeaderProps) {
  return (
    <header className="pt-safe relative z-header shrink-0 border-b border-border bg-bg">
      <div className="flex min-h-[56px] items-center gap-1 px-2 sm:px-3">
        <IconButton label="Open menu" onClick={onOpenMenu} className="lg:hidden">
          <Menu className="h-5 w-5" />
        </IconButton>
        {onExpandSidebar && (
          <IconButton label="Show sidebar" onClick={onExpandSidebar} className="hidden lg:inline-flex">
            <PanelLeftOpen className="h-5 w-5" />
          </IconButton>
        )}
        <div className="min-w-0 flex-1 px-1">
          <div className="flex items-center gap-1.5 min-w-0">
            <EngineIcon engine={externalEngine(agent, model, title)} className="h-4 w-4 shrink-0" />
            <h1 className="truncate text-[15px] font-semibold">{title}</h1>
          </div>
          <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-muted">
            {compacting ? (
              onOpenCompaction ? (
                <button
                  type="button"
                  onClick={onOpenCompaction}
                  aria-label="Inspect live compaction"
                  title="Inspect live compaction"
                  className="flex items-center gap-1.5 rounded text-accent hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[rgb(var(--accent))]"
                >
                  <span className="pulse-dot h-1.5 w-1.5 rounded-full bg-working" />
                  Compacting {(compactingSince ?? turnStartedAt) !== null && <Elapsed since={(compactingSince ?? turnStartedAt)!} />}
                </button>
              ) : (
                <span className="flex items-center gap-1.5 text-accent">
                  <span className="pulse-dot h-1.5 w-1.5 rounded-full bg-working" />
                  Compacting {(compactingSince ?? turnStartedAt) !== null && <Elapsed since={(compactingSince ?? turnStartedAt)!} />}
                </span>
              )
            ) : running || activeSubagents > 0 ? (
              <span className="flex items-center gap-1.5 text-accent">
                <span className="pulse-dot h-1.5 w-1.5 rounded-full bg-working" />
                {running ? 'Running' : 'Working'} {turnStartedAt !== null && <Elapsed since={turnStartedAt} />}
                {activeSubagents > 0 && <span>({activeSubagents} subagent{activeSubagents > 1 ? 's' : ''})</span>}
              </span>
            ) : (
              <span>Idle</span>
            )}
            {automation && (
              <button
                type="button"
                onClick={automation.onOpen}
                className="inline-flex min-w-0 items-center gap-1 rounded px-1 text-muted hover:bg-raised hover:text-fg"
                title="Open the automation that started this session"
              >
                <CalendarClock className="h-3 w-3 shrink-0" aria-hidden />
                <span className="truncate">Run of {automation.name}</span>
              </button>
            )}
            {ownerSession && (
              <button
                type="button"
                onClick={ownerSession.onOpen}
                data-owner-session={ownerSession.title}
                className="inline-flex min-w-0 max-w-full items-center gap-1 rounded px-1 text-muted hover:bg-raised hover:text-fg"
                title={`Back to ${ownerSession.title}`}
              >
                <ArrowLeft className="h-3 w-3 shrink-0" aria-hidden />
                <span className="truncate">Back to {ownerSession.title}</span>
              </button>
            )}
          </div>
        </div>
        {onToggleTerminal && (
          <button
            type="button"
            onClick={onToggleTerminal}
            aria-label="Toggle project terminal"
            aria-pressed={terminalOpen}
            title="Toggle project terminal (Ctrl+`)"
            className={clsx(
              'relative inline-flex h-9 items-center gap-1 rounded-lg border px-2 text-xs font-medium transition-colors',
              terminalOpen
                ? 'border-accent/40 bg-accent/15 text-accent'
                : 'border-transparent text-muted hover:bg-raised hover:text-fg',
            )}
          >
            <Terminal className="h-4 w-4" />
            {terminalCount > 0 && (
              <span className="rounded-full bg-raised px-1.5 py-0.5 text-[10px] leading-none text-fg">
                {terminalCount}
              </span>
            )}
          </button>
        )}
        {overview}
        {telemetry}
        {(projectPath || serverName) && (
          <div className="hidden min-w-0 items-center gap-2 text-xs text-muted md:flex">
            {projectPath && (
              <span
                className="inline-flex max-w-[200px] items-center gap-1 truncate rounded-md bg-raised/60 px-2 py-1 font-mono text-[11px] text-muted"
                title={projectPath}
              >
                <Folder className="h-3 w-3 shrink-0 text-faint" aria-hidden />
                <span className="truncate">{projectBasename(projectPath)}</span>
              </span>
            )}
            {serverName && (
              <span
                className="inline-flex max-w-[140px] items-center gap-1.5 truncate text-[11px] text-faint"
                title={connection ? `${serverName} (${connection})` : serverName}
              >
                {connection && (
                  <span
                    className={clsx(
                      'h-1.5 w-1.5 shrink-0 rounded-full',
                      connection === 'open' ? 'bg-accent' : connection === 'connecting' ? 'bg-warn' : 'bg-danger',
                    )}
                    aria-hidden
                  />
                )}
                <span className="truncate">{serverName}</span>
              </span>
            )}
          </div>
        )}
        {running && !compacting && (
          <IconButton label="Stop" onClick={onStop} className="hidden md:inline-flex">
            <Square className="h-4 w-4 fill-current" />
          </IconButton>
        )}
      </div>
    </header>
  );
}
