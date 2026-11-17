import { clsx } from 'clsx';
import { Bot, ChevronDown, ChevronsDownUp, FileDiff, MoreVertical, RefreshCw } from 'lucide-react';
import { useRef, useState } from 'react';
import type { ContextView } from '../../../session/telemetry';
import type { SessionChanges, SubagentEntry } from '../../../session/overviewModel';
import type { SessionMcp } from '../../../session/useSessionMcp';
import { Menu, MenuItem } from '../../ui/Menu';
import { Spinner } from '../../ui/primitives';
import { ContextRing } from '../TelemetryChip';
import type { ChildRef } from '../tools/subagent';
import { STATUS_TEXT, SubagentGlyph } from '../tools/SubagentRow';
import { McpSection } from './McpSection';
import { ProcessesSection, type ProcessesOverview } from './ProcessesSection';
import { QuotaSection } from './QuotaSection';
import { DiffMeta, OverviewRow } from './parts';
import type { AntigravityQuotaSnapshot } from '../../../api/types';
import type { QuotaProvider } from '../../../session/quotaModel';

export interface OverviewData {
  changes: SessionChanges;
  subagents: SubagentEntry[];
  mcp: SessionMcp;
  modelLabel: string | null;
  context: ContextView;
  /** The session's currently selected model id; gates the Antigravity quota section. */
  selectedModel: string | null;
  /** Quota state from `useQuota`; null when polling is disabled. */
  quota: { provider?: QuotaProvider; snapshot: AntigravityQuotaSnapshot | null; stale: boolean } | null;
  /** Background processes (`useSessionProcesses`); the section hides when empty. */
  processes?: ProcessesOverview;
}

const headerButton =
  'inline-flex h-6 w-6 items-center justify-center rounded-md text-faint transition-colors hover:bg-raised hover:text-fg focus-visible:bg-raised focus-visible:outline-none';

function SubagentList({ entries, onOpen }: { entries: SubagentEntry[]; onOpen: (ref: ChildRef) => void }) {
  // Newest first; running ones float to the top.
  const ordered = [...entries].reverse().sort((a, b) => Number(b.state === 'running') - Number(a.state === 'running'));
  return (
    <ul className="scroll-thin max-h-56 overflow-y-auto pb-0.5" aria-label="Subagents">
      {ordered.map((entry) => (
        <li key={entry.callId}>
          <button
            type="button"
            disabled={!entry.ref}
            onClick={() => entry.ref && onOpen(entry.ref)}
            title={entry.task || entry.agent}
            aria-label={`${entry.agent} subagent, ${STATUS_TEXT[entry.state]}${entry.ref ? ', open transcript' : ''}`}
            className="flex h-7 touch:h-9 w-full items-center gap-2.5 rounded-md pl-2.5 pr-2 text-left hover:bg-raised/70 focus-visible:bg-raised focus-visible:outline-none disabled:cursor-default"
          >
            <span className="flex w-4 shrink-0 justify-center">
              <SubagentGlyph state={entry.state} />
            </span>
            <span className={clsx('shrink-0', entry.state === 'running' ? 'shimmer-text' : entry.state === 'failed' ? 'text-danger' : 'text-fg/90')}>
              {entry.agent}
            </span>
            <span className="min-w-0 flex-1 truncate text-xs text-faint">{entry.task}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}

/**
 * Session Overview: edits, subagents, background processes, MCP servers and a model/context footer.
 * `floating` is the gutter card (with collapse + ⋮ menu); `popover` is the body
 * of the header popover / phone sheet.
 */
export function OverviewCard({
  data,
  mode,
  onJumpToChange,
  onOpenChild,
  onCollapse,
}: {
  data: OverviewData;
  mode: 'floating' | 'popover';
  onJumpToChange: (callId: string) => void;
  onOpenChild: (ref: ChildRef) => void;
  onCollapse?: () => void;
}) {
  const { changes, subagents, mcp, modelLabel, context, quota } = data;
  const [agentsOpen, setAgentsOpen] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  const menuRef = useRef<HTMLButtonElement>(null);
  const running = subagents.filter((s) => s.state === 'running').length;
  const floating = mode === 'floating';

  return (
    <section
      aria-label="Session overview"
      className={clsx(
        'flex min-h-0 flex-col text-[13px] leading-5',
        floating && 'max-h-full rounded-xl border border-border bg-surface shadow-lg shadow-black/[0.06] dark:shadow-black/30',
      )}
    >
      <header className="flex h-9 shrink-0 items-center gap-1 pl-3.5 pr-2 pt-0.5">
        <h2 className="flex-1 text-[13px] font-medium text-faint">Overview</h2>
        {mcp.loading && mcp.data && <Spinner className="h-3.5 w-3.5 text-faint" />}
        {floating ? (
          <>
            {onCollapse && (
              <button type="button" className={headerButton} onClick={onCollapse} aria-label="Collapse overview" title="Collapse">
                <ChevronDown className="h-4 w-4 rotate-180" />
              </button>
            )}
            <button
              ref={menuRef}
              type="button"
              className={headerButton}
              onClick={() => setMenuOpen((v) => !v)}
              aria-label="Overview options"
              aria-haspopup="menu"
              aria-expanded={menuOpen}
            >
              <MoreVertical className="h-4 w-4" />
            </button>
          </>
        ) : (
          <button type="button" className={headerButton} onClick={mcp.refresh} aria-label="Refresh overview" title="Refresh">
            <RefreshCw className="h-3.5 w-3.5" />
          </button>
        )}
      </header>

      <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-1 pb-1">
        <OverviewRow
          icon={<FileDiff className="h-4 w-4" />}
          label="Changes"
          meta={changes.edits > 0 ? <DiffMeta added={changes.added} removed={changes.removed} /> : <span className="text-faint">No edits yet</span>}
          onClick={changes.lastCallId ? () => onJumpToChange(changes.lastCallId as string) : undefined}
          title={changes.edits > 0 ? `${changes.edits} edit${changes.edits === 1 ? '' : 's'} · jump to the latest` : undefined}
        />
        <OverviewRow
          icon={running > 0 ? <Spinner className="h-3.5 w-3.5 text-accent" /> : <Bot className="h-4 w-4" />}
          label="Subagents"
          meta={
            subagents.length === 0 ? (
              <span className="text-faint">None</span>
            ) : (
              <>
                <span className="rounded-full bg-raised px-1.5 text-[11px] font-medium leading-[18px] text-muted tabular-nums">{subagents.length}</span>
                {running > 0 && <span className="text-accent">{running} running</span>}
              </>
            )
          }
          onClick={subagents.length > 0 ? () => setAgentsOpen((v) => !v) : undefined}
          expanded={subagents.length > 0 ? agentsOpen : undefined}
        />
        {agentsOpen && subagents.length > 0 && <SubagentList entries={subagents} onOpen={onOpenChild} />}
        {data.processes && <ProcessesSection data={data.processes} />}
        <div className="mx-2.5 my-1 h-px bg-border/70" />
        <McpSection data={mcp.data} loading={mcp.loading} checking={mcp.checking} error={mcp.error} onRetry={mcp.reload} onCheck={mcp.refresh} />
        {quota && (
          <QuotaSection provider={quota.provider ?? 'antigravity'} snapshot={quota.snapshot} stale={quota.stale} />
        )}
      </div>

      {(modelLabel || context.used !== null) && (
        <footer className="flex h-9 shrink-0 items-center gap-2 border-t border-border/70 px-3.5 text-xs text-faint">
          <span className="min-w-0 flex-1 truncate" title={modelLabel ?? undefined}>
            {modelLabel ?? 'Model'}
          </span>
          {context.used !== null && (
            <span className="flex shrink-0 items-center gap-1.5 tabular-nums" title="Context window used">
              <ContextRing view={context} size={13} />
              {context.percentLabel ?? '—'}
            </span>
          )}
        </footer>
      )}

      {menuOpen && (
        <Menu anchorRef={menuRef} onClose={() => setMenuOpen(false)} label="Overview options" width={180}>
          {onCollapse && (
            <MenuItem
              icon={<ChevronsDownUp className="h-4 w-4" />}
              onSelect={() => {
                setMenuOpen(false);
                onCollapse();
              }}
            >
              Collapse
            </MenuItem>
          )}
          <MenuItem
            icon={<RefreshCw className="h-4 w-4" />}
            onSelect={() => {
              setMenuOpen(false);
              mcp.refresh();
            }}
          >
            Refresh
          </MenuItem>
        </Menu>
      )}
    </section>
  );
}
