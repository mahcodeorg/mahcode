import { clsx } from 'clsx';
import { ArrowLeft, CalendarClock, Folder, Gauge, Terminal } from 'lucide-react';
import type { ConnectionState } from '../../../api/ws';
import { formatTokens } from '../../../lib/format';
import type { ContextView } from '../../../session/telemetry';
import { BotAvatar } from '../../bots/BotAvatar';
import type { AutomationLink, OwnerSessionLink } from '../SessionHeader';
import { GaugeBar } from '../../sidebar/SessionCardGauge';
import { contextGauge } from '../../sidebar/sessionCardStats';
import { GAUGE_TEXT } from '../../sidebar/sessionCardStyle';
import { OverviewRow } from './parts';

export interface SessionInfo {
  view: ContextView;
  /** Opens the telemetry panel (context, tokens, watchdog, compaction). */
  onOpenContext: () => void;
  /** Opens a new project terminal tab. */
  terminal?: { onOpen: () => void } | null;
  projectPath?: string | null;
  serverName?: string | null;
  connection?: ConnectionState;
  automation?: AutomationLink | null;
  ownerSession?: OwnerSessionLink | null;
}

function basename(path: string): string {
  const parts = path.replace(/[\\/]+$/, '').split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

/**
 * Session facts that used to crowd the session header on desktop: context
 * use, the project terminal, project folder and host, and where the session
 * came from. Shown at the top of the Overview card.
 */
export function SessionInfoRows({ info }: { info: SessionInfo }) {
  const { view } = info;
  const pct = view.percentLabel ?? (view.used === null ? 'not reported yet' : null);
  const gauge = contextGauge(view.percentKnown ? view.used : null, view.window);
  const hasBotOwner = Boolean(info.ownerSession && (info.ownerSession.isBot || info.ownerSession.botIcon));
  return (
    <>
      {hasBotOwner && info.ownerSession && (
        <button
          type="button"
          onClick={info.ownerSession.onOpen}
          data-owner-bot={info.ownerSession.title}
          aria-label={`Back to ${info.ownerSession.title}`}
          className="group mb-1.5 flex w-full items-center gap-2.5 rounded-xl bg-fg/[0.035] p-2.5 text-left ring-1 ring-fg/[0.07] transition-all hover:bg-fg/[0.06] hover:ring-accent/35 focus-visible:bg-fg/[0.06] focus-visible:outline-none focus-visible:ring-accent/50"
        >
          <BotAvatar
            icon={info.ownerSession.botIcon ?? ''}
            sizeClass="h-8 w-8"
            roundedClass="rounded-lg"
            alt={info.ownerSession.title}
          />
          <span className="min-w-0 flex-1">
            <span className="block text-[10px] font-medium uppercase tracking-wider text-muted">Managed by</span>
            <span className="block truncate text-xs font-semibold text-fg">{info.ownerSession.title}</span>
          </span>
          <span className="inline-flex shrink-0 items-center gap-1 rounded-md bg-fg/[0.05] px-2 py-1 text-[11px] font-medium text-muted transition-colors group-hover:bg-accent/15 group-hover:text-accent">
            <ArrowLeft className="h-3 w-3" aria-hidden />
            Back
          </span>
        </button>
      )}
      <OverviewRow
        icon={<Gauge className="h-4 w-4" />}
        label="Context"
        meta={
          <>
            {view.percentKnown && <GaugeBar gauge={gauge} className="h-1 w-10" />}
            {pct && <span className={clsx('tabular-nums', view.percentKnown ? GAUGE_TEXT[gauge.level] : 'text-faint')}>{pct}</span>}
            {view.used !== null && <span className="tabular-nums text-faint">{formatTokens(view.used)} tokens</span>}
          </>
        }
        onClick={info.onOpenContext}
        title="Context, tokens and compaction"
      />
      {info.terminal && (
        <OverviewRow
          icon={<Terminal className="h-4 w-4" />}
          label="Terminal"
          meta={<span className="text-faint">New tab</span>}
          onClick={info.terminal.onOpen}
          title="Open a terminal in this workspace as a new tab"
        />
      )}
      {(info.projectPath || info.serverName) && (
        <OverviewRow
          icon={<Folder className="h-4 w-4" />}
          label={info.projectPath ? basename(info.projectPath) : 'Project'}
          title={[info.projectPath, info.serverName && `${info.serverName}${info.connection ? ` (${info.connection})` : ''}`].filter(Boolean).join(' · ')}
          meta={
            info.serverName ? (
              <span className="flex min-w-0 items-center gap-1.5 text-faint">
                {info.connection && (
                  <span
                    className={clsx(
                      'h-1.5 w-1.5 shrink-0 rounded-full',
                      info.connection === 'open' ? 'bg-success' : info.connection === 'connecting' ? 'bg-warn' : 'bg-danger',
                    )}
                    aria-hidden
                  />
                )}
                <span className="truncate">{info.serverName}</span>
              </span>
            ) : null
          }
        />
      )}
      {info.automation && (
        <OverviewRow icon={<CalendarClock className="h-4 w-4" />} label="Run of" meta={<span className="truncate text-muted">{info.automation.name}</span>} onClick={info.automation.onOpen} />
      )}
      {info.ownerSession && !hasBotOwner && (
        <OverviewRow icon={<ArrowLeft className="h-4 w-4" />} label="Back to" meta={<span className="truncate text-muted">{info.ownerSession.title}</span>} onClick={info.ownerSession.onOpen} />
      )}
      <div className="mx-2.5 my-1 h-px bg-border/60" />
    </>
  );
}
