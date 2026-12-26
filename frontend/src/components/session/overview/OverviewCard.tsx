import { clsx } from 'clsx';
import { ArrowUpRight, Bot, ChevronDown, ChevronsDownUp, FileCode2, FileDiff, MessageSquare, MoreVertical, RefreshCw } from 'lucide-react';
import { useRef, useState } from 'react';
import type { AntigravityQuotaSnapshot } from '../../../api/types';
import type { AttachedSessionEntry, AttachedSessionState, FileChangeEntry, SessionChanges, SubagentEntry } from '../../../session/overviewModel';
import type { QuotaProvider } from '../../../session/quotaModel';
import type { SessionMcp } from '../../../session/useSessionMcp';
import { Menu, MenuItem } from '../../ui/Menu';
import { Sheet } from '../../ui/Sheet';
import { Button, Spinner } from '../../ui/primitives';
import { DiffStatsBadge } from '../tools/DiffToolCard';
import { DiffView } from '../tools/DiffView';
import type { ChildRef } from '../tools/subagent';
import { STATUS_TEXT, SubagentGlyph } from '../tools/SubagentRow';
import { CompactionCard, type CompactionView } from './CompactionCard';
import { McpSection } from './McpSection';
import { ProcessesSection, type ProcessesOverview } from './ProcessesSection';
import { QuotaSection } from './QuotaSection';
import { SessionInfoRows, type SessionInfo } from './SessionInfoRows';
import { DiffMeta, OverviewRow } from './parts';

export interface OverviewData {
  changes: SessionChanges;
  fileChanges?: FileChangeEntry[];
  subagents: SubagentEntry[];
  /** Attached sessions owned by this session; the section hides when empty. */
  attachedSessions?: AttachedSessionEntry[];
  mcp: SessionMcp;
  /** Quota state from `useQuota`; null when polling is disabled. */
  quota?: {
    provider?: QuotaProvider;
    snapshot: AntigravityQuotaSnapshot | null;
    stale: boolean;
    loading?: boolean;
    onRefresh?: () => void;
  } | null;
  /** Background processes (`useSessionProcesses`); the section hides when empty. */
  processes?: ProcessesOverview;
  /** Session facts moved out of the desktop header (context, terminal, project). */
  info?: SessionInfo | null;
  /** The running compaction, if any. */
  compaction?: CompactionView | null;
}

const headerButton =
  'inline-flex h-6 w-6 items-center justify-center rounded-md text-faint transition-colors hover:bg-fg/[0.07] hover:text-fg focus-visible:bg-fg/[0.07] focus-visible:outline-none';

function fileBasename(path: string): string {
  const parts = path.split('/').filter(Boolean);
  return parts[parts.length - 1] ?? path;
}

function FileChangesList({
  files,
  onSelect,
  onJumpToChange,
}: {
  files: FileChangeEntry[];
  onSelect: (file: FileChangeEntry) => void;
  onJumpToChange: (callId: string) => void;
}) {
  return (
    <ul className="scroll-thin max-h-48 overflow-y-auto pb-0.5" aria-label="Modified files">
      {files.map((file) => {
        const name = fileBasename(file.path);
        return (
          <li key={file.path} className="group/file flex items-center gap-1 rounded-md pr-1 hover:bg-fg/[0.05]">
            <button
              type="button"
              onClick={() => onSelect(file)}
              title={file.path}
              aria-label={`Inspect diff for ${file.path}`}
              className="flex h-7 touch:h-9 min-w-0 flex-1 items-center gap-2 pl-2.5 pr-1 text-left focus-visible:bg-fg/[0.07] focus-visible:outline-none"
            >
              <FileCode2 className="h-3.5 w-3.5 shrink-0 text-faint" aria-hidden />
              <span className="min-w-0 flex-1 truncate font-mono text-xs text-fg/90">{name}</span>
              <span className="shrink-0 text-[11px]">
                <DiffMeta added={file.added} removed={file.removed} />
              </span>
            </button>
            <button
              type="button"
              onClick={() => onJumpToChange(file.lastCallId)}
              title="Jump to latest in chat"
              aria-label={`Jump to ${name} in chat`}
              className="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded text-faint transition-opacity hover:bg-fg/[0.07] hover:text-fg can-hover:opacity-0 can-hover:group-hover/file:opacity-100 can-hover:group-focus-within/file:opacity-100 can-hover:focus-visible:opacity-100"
            >
              <ArrowUpRight className="h-3 w-3" aria-hidden />
            </button>
          </li>
        );
      })}
    </ul>
  );
}

export function FileDiffModal({
  file,
  onClose,
  onJumpToChange,
}: {
  file: FileChangeEntry;
  onClose: () => void;
  onJumpToChange: (callId: string) => void;
}) {
  return (
    <Sheet
      title={fileBasename(file.path)}
      onClose={onClose}
      size="lg"
      footer={
        <div className="flex items-center justify-between gap-2">
          <Button
            variant="ghost"
            onClick={() => {
              onClose();
              onJumpToChange(file.lastCallId);
            }}
          >
            <ArrowUpRight className="h-4 w-4" aria-hidden />
            Jump to latest in chat
          </Button>
          <Button variant="secondary" onClick={onClose}>
            Close
          </Button>
        </div>
      }
    >
      <div className="space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border/60 bg-fg/[0.04] px-3 py-2">
          <span className="min-w-0 break-all font-mono text-xs text-muted">{file.path}</span>
          <DiffStatsBadge added={file.added} removed={file.removed} />
        </div>
        {file.diffs.map((diff, i) => (
          <div key={i} className="space-y-1.5">
            {file.diffs.length > 1 && (
              <div className="flex items-center justify-between text-xs text-faint">
                <span>
                  Edit {i + 1} of {file.diffs.length}
                </span>
                <DiffStatsBadge added={diff.stats.added} removed={diff.stats.removed} />
              </div>
            )}
            <DiffView file={diff} />
          </div>
        ))}
      </div>
    </Sheet>
  );
}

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
            className="flex h-7 touch:h-9 w-full items-center gap-2.5 rounded-md pl-2.5 pr-2 text-left hover:bg-fg/[0.05] focus-visible:bg-fg/[0.07] focus-visible:outline-none disabled:cursor-default"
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

const ATTACHED_STATUS_TEXT: Record<AttachedSessionState, string> = {
  running: 'Running',
  idle: 'Idle',
  failed: 'Failed',
  completed: 'Completed',
};

function AttachedSessionDot({ state }: { state: AttachedSessionState }) {
  if (state === 'running') return <span className="pulse-dot h-2 w-2 rounded-full bg-working" aria-label="running" />;
  if (state === 'failed') return <span className="h-2 w-2 rounded-full bg-danger" aria-label="failed" />;
  if (state === 'completed') return <span className="h-2 w-2 rounded-full bg-success/80" aria-label="completed" />;
  return <span className="h-2 w-2 rounded-full bg-faint" aria-label="idle" />;
}

function AttachedSessionsSection({ entries, onOpen }: { entries: AttachedSessionEntry[]; onOpen?: (sessionId: string) => void }) {
  const [open, setOpen] = useState(true);
  if (entries.length === 0) return null;
  const running = entries.filter((e) => e.state === 'running').length;
  // Running ones float to the top, newest first within same state.
  const ordered = [...entries].reverse().sort((a, b) => Number(b.state === 'running') - Number(a.state === 'running'));
  return (
    <div>
      <OverviewRow
        icon={running > 0 ? <Spinner className="h-3.5 w-3.5 text-accent" /> : <MessageSquare className="h-4 w-4" />}
        label="Sessions"
        meta={
          <>
            <span className="rounded-full bg-fg/10 px-1.5 text-[11px] font-medium leading-[18px] text-muted tabular-nums">{entries.length}</span>
            {running > 0 && <span className="text-accent">{running} running</span>}
          </>
        }
        onClick={() => setOpen((v) => !v)}
        expanded={open}
      />
      {open && (
        <ul className="scroll-thin max-h-56 overflow-y-auto pb-0.5" aria-label="Attached sessions">
          {ordered.map((entry) => (
            <li key={entry.id}>
              <button
                type="button"
                disabled={!onOpen}
                onClick={() => onOpen?.(entry.id)}
                title={entry.model ? `${entry.title} (${entry.model})` : entry.title}
                aria-label={`${entry.title}, ${ATTACHED_STATUS_TEXT[entry.state]}, open session`}
                className="flex h-7 touch:h-9 w-full items-center gap-2.5 rounded-md pl-2.5 pr-2 text-left hover:bg-fg/[0.05] focus-visible:bg-fg/[0.07] focus-visible:outline-none disabled:cursor-default"
              >
                <span className="flex w-4 shrink-0 justify-center">
                  <AttachedSessionDot state={entry.state} />
                </span>
                <span className={clsx('min-w-0 flex-1 truncate', entry.state === 'running' ? 'shimmer-text' : entry.state === 'failed' ? 'text-danger' : 'text-fg/90')}>
                  {entry.title}
                </span>
                {entry.model && <span className="max-w-[90px] shrink-0 truncate text-[11px] text-faint">{entry.model}</span>}
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/**
 * Session Overview: edits, subagents, attached sessions, background processes, and MCP servers.
 * `floating` is the gutter card (with collapse + ⋮ menu); `popover` is the body
 * of the header popover / phone sheet.
 */
export function OverviewCard({
  data,
  mode,
  onJumpToChange,
  onOpenChild,
  onOpenAttachedSession,
  onOpenFile,
  onOpenCompaction,
  onCollapse,
  defaultChangesOpen = false,
}: {
  data: OverviewData;
  mode: 'floating' | 'popover';
  onJumpToChange: (callId: string) => void;
  onOpenChild: (ref: ChildRef) => void;
  onOpenAttachedSession?: (sessionId: string) => void;
  /** Shows a file's diff; the host renders `FileDiffModal` outside this card. */
  onOpenFile?: (file: FileChangeEntry) => void;
  onOpenCompaction?: () => void;
  onCollapse?: () => void;
  defaultChangesOpen?: boolean;
}) {
  const { changes, fileChanges = [], subagents, attachedSessions = [], mcp } = data;
  const [changesOpen, setChangesOpen] = useState(defaultChangesOpen);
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
        floating && 'max-h-full rounded-xl border border-border/60 bg-shell shadow-xl shadow-black/10 dark:shadow-black/50',
      )}
    >
      <header className="flex h-9 shrink-0 items-center gap-1 pl-3.5 pr-2 pt-0.5">
        <h2 className="flex-1 text-[11px] font-semibold uppercase tracking-wider text-faint">Overview</h2>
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
        <CompactionCard compaction={data.compaction ?? null} onOpen={onOpenCompaction} />
        {data.info && <SessionInfoRows info={data.info} />}
        <OverviewRow
          icon={<FileDiff className="h-4 w-4" />}
          label="Changes"
          meta={changes.edits > 0 ? <DiffMeta added={changes.added} removed={changes.removed} /> : <span className="text-faint">No edits yet</span>}
          onClick={
            fileChanges.length > 0
              ? () => setChangesOpen((v) => !v)
              : changes.lastCallId
                ? () => onJumpToChange(changes.lastCallId as string)
                : undefined
          }
          expanded={fileChanges.length > 0 ? changesOpen : undefined}
          title={
            fileChanges.length > 0
              ? `${changes.edits} edit${changes.edits === 1 ? '' : 's'} across ${fileChanges.length} file${fileChanges.length === 1 ? '' : 's'}`
              : changes.edits > 0
                ? `${changes.edits} edit${changes.edits === 1 ? '' : 's'} · jump to the latest`
                : undefined
          }
        />
        {changesOpen && fileChanges.length > 0 && (
          <FileChangesList files={fileChanges} onSelect={(file) => onOpenFile?.(file)} onJumpToChange={onJumpToChange} />
        )}
        <OverviewRow
          icon={running > 0 ? <Spinner className="h-3.5 w-3.5 text-accent" /> : <Bot className="h-4 w-4" />}
          label="Subagents"
          meta={
            subagents.length === 0 ? (
              <span className="text-faint">None</span>
            ) : (
              <>
                <span className="rounded-full bg-fg/10 px-1.5 text-[11px] font-medium leading-[18px] text-muted tabular-nums">{subagents.length}</span>
                {running > 0 && <span className="text-accent">{running} running</span>}
              </>
            )
          }
          onClick={subagents.length > 0 ? () => setAgentsOpen((v) => !v) : undefined}
          expanded={subagents.length > 0 ? agentsOpen : undefined}
        />
        {agentsOpen && subagents.length > 0 && <SubagentList entries={subagents} onOpen={onOpenChild} />}
        {attachedSessions.length > 0 && (
          <AttachedSessionsSection entries={attachedSessions} onOpen={onOpenAttachedSession} />
        )}
        {data.processes && <ProcessesSection data={data.processes} />}
        <div className="mx-2.5 my-1 h-px bg-border/60" />
        <McpSection data={mcp.data} loading={mcp.loading} checking={mcp.checking} error={mcp.error} onRetry={mcp.reload} onCheck={mcp.refresh} />
        {data.quota && (
          <QuotaSection
            provider={data.quota.provider ?? 'antigravity'}
            snapshot={data.quota.snapshot}
            stale={data.quota.stale}
            loading={data.quota.loading}
            onRefresh={data.quota.onRefresh}
          />
        )}
      </div>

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
