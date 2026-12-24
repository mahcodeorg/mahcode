import { clsx } from 'clsx';
import { Plug } from 'lucide-react';
import { useState } from 'react';
import type { McpServerStatus } from '../../../api/types';
import { mcpListView, readMcpOpen, writeMcpOpen, type McpKind, type McpListView, type McpRow } from '../../../session/overviewModel';
import { OverviewRow } from './parts';

const DOT: Record<McpKind, string> = {
  connected: 'bg-success',
  connecting: 'bg-warn pulse-dot',
  idle: 'bg-faint',
  blocked: 'bg-warn',
  failed: 'bg-danger',
  disabled: 'bg-faint/60',
};

const KIND_LABEL: Record<McpKind, string> = {
  connected: 'Connected',
  connecting: 'Connecting',
  idle: 'Not started',
  blocked: 'Blocked until the project is trusted',
  failed: 'Failed',
  disabled: 'Disabled',
};

export function McpDot({ kind }: { kind: McpKind }) {
  return <span className={clsx('inline-block h-[7px] w-[7px] shrink-0 rounded-full', DOT[kind])} role="img" aria-label={KIND_LABEL[kind]} />;
}

function ServerRow({ row, open, onToggle }: { row: McpRow; open: boolean; onToggle: () => void }) {
  const muted = row.kind === 'disabled';
  return (
    <li>
      <button
        type="button"
        onClick={onToggle}
        aria-expanded={open}
        title={`${row.name}: ${row.detail}`}
        className="flex h-7 touch:h-9 w-full items-center gap-2.5 rounded-md pl-2.5 pr-2 text-left hover:bg-fg/[0.05] focus-visible:bg-fg/[0.07] focus-visible:outline-none"
      >
        <span className="flex w-4 shrink-0 justify-center">
          <McpDot kind={row.kind} />
        </span>
        <span className={clsx('min-w-0 flex-1 truncate', muted ? 'text-faint' : 'text-fg/90')}>{row.name}</span>
        <span
          className={clsx(
            'shrink-0 text-xs tabular-nums',
            row.kind === 'failed' ? 'text-danger/90' : row.kind === 'blocked' ? 'text-warn' : 'text-faint',
          )}
        >
          {row.meta}
        </span>
      </button>
      {open && (
        <div className="mb-1 ml-9 mr-2 space-y-0.5 rounded-md bg-fg/[0.05] px-2 py-1.5 text-xs">
          <p className={clsx('break-words', row.kind === 'failed' ? 'text-danger' : 'text-muted')}>{row.detail || KIND_LABEL[row.kind]}</p>
          <p className="text-faint">
            Source: <span className="text-muted">{row.source}</span>
          </p>
        </div>
      )}
    </li>
  );
}

function browserStorage(): Storage | null {
  try {
    return typeof localStorage === 'undefined' ? null : localStorage;
  } catch {
    return null;
  }
}

/** The header's one-line state; problems show while the list is folded. */
function summaryOf(view: McpListView, checking: boolean): { text: string; tone: string }[] {
  if (view.total === 0) return [{ text: 'none configured', tone: 'text-faint' }];
  if (view.enabled === 0) return [{ text: 'all disabled', tone: 'text-faint' }];
  const parts = [
    {
      text: checking && view.idle > 0 ? 'Checking…' : `${view.connected}/${view.enabled} connected`,
      tone: 'text-faint',
    },
  ];
  if (view.failed > 0) parts.push({ text: `${view.failed} failed`, tone: 'font-medium text-danger' });
  if (view.blocked > 0) parts.push({ text: `${view.blocked} blocked`, tone: 'text-warn' });
  if (view.connecting > 0) parts.push({ text: `${view.connecting} connecting`, tone: 'text-warn' });
  return parts;
}

const headerAction = 'mr-1 shrink-0 rounded px-1 text-xs text-muted hover:bg-fg/[0.07] hover:text-fg disabled:opacity-50';

/**
 * MCP servers configured for the session's project, folded to the header's
 * summary until opened (remembered). Open: up to four enabled servers as
 * compact status rows, "See all (N)" expands inline to every
 * server (disabled ones included); a row click shows its full status/error.
 * Statuses come from the daemon's last discovery; "Check now" (shown while a
 * server is still `not started`) runs real discovery, which starts servers.
 */
export function McpSection({
  data,
  loading,
  checking = false,
  error,
  onRetry,
  onCheck,
  defaultOpen,
}: {
  data: McpServerStatus[] | null;
  loading: boolean;
  /** A live check is running (auto on open, or Check now). */
  checking?: boolean;
  error: string | null;
  /** Re-read cached statuses after a failed load. */
  onRetry: () => void;
  /** Run real discovery (connects to and spawns servers). */
  onCheck: () => void;
  defaultOpen?: boolean;
}) {
  const [open, setOpen] = useState(() => defaultOpen ?? readMcpOpen(browserStorage()));
  const [expanded, setExpanded] = useState(false);
  const [openName, setOpenName] = useState<string | null>(null);
  const view = mcpListView(data ?? [], expanded);

  const toggle = () => {
    writeMcpOpen(browserStorage(), !open);
    setOpen(!open);
  };
  const parts = data
    ? summaryOf(view, checking)
    : error && !loading
      ? [{ text: 'Couldn’t load', tone: 'text-danger' }]
      : [{ text: 'Loading…', tone: 'text-faint' }];
  const summary = parts.map((p) => p.text).join(' · ');
  const meta = (
    <span className="min-w-0 truncate tabular-nums">
      {parts.map((part, index) => (
        <span key={part.text} className={part.tone}>
          {index > 0 && <span className="text-faint"> · </span>}
          {part.text}
        </span>
      ))}
    </span>
  );

  return (
    <div>
      <div className="flex items-center">
        <div className="min-w-0 flex-1">
          <OverviewRow
            icon={<Plug className="h-4 w-4" />}
            label="MCP servers"
            meta={meta}
            onClick={toggle}
            expanded={open}
            title={`MCP servers: ${summary}`}
          />
        </div>
        {view.idle > 0 && !checking && (
          <button type="button" onClick={onCheck} disabled={loading} title="Connect to the configured servers to check their status" className={headerAction}>
            Check now
          </button>
        )}
        {!open && !data && !loading && error && (
          <button type="button" onClick={onRetry} title={error} className={headerAction}>
            Retry
          </button>
        )}
      </div>
      {open && (
        <ul className="pb-0.5" aria-label="MCP servers">
          {!data && loading && (
            <li className="flex h-7 items-center gap-2.5 pl-2.5 pr-2 text-faint">
              <span className="flex w-4 shrink-0 justify-center">
                <McpDot kind="connecting" />
              </span>
              Loading…
            </li>
          )}
          {!data && !loading && error && (
            <li className="flex h-7 items-center gap-2.5 pl-2.5 pr-2">
              <span className="flex w-4 shrink-0 justify-center">
                <McpDot kind="failed" />
              </span>
              <span className="min-w-0 flex-1 truncate text-danger/90" title={error}>
                Couldn’t load status
              </span>
              <button type="button" onClick={onRetry} className="shrink-0 rounded px-1 text-xs text-muted hover:bg-fg/[0.07] hover:text-fg">
                Retry
              </button>
            </li>
          )}
          {data && view.total === 0 && <li className="flex h-7 items-center pl-9 pr-2 text-faint">No servers configured</li>}
          {data && view.total > 0 && view.enabled === 0 && !expanded && (
            <li className="flex h-7 items-center pl-9 pr-2 text-faint">All servers disabled</li>
          )}
          {view.rows.map((row) => (
            <ServerRow
              key={`${row.source}|${row.name}`}
              row={row}
              open={openName === `${row.source}|${row.name}`}
              onToggle={() => setOpenName((v) => (v === `${row.source}|${row.name}` ? null : `${row.source}|${row.name}`))}
            />
          ))}
          {view.hasMore && (
            <li>
              <button
                type="button"
                onClick={() => setExpanded((v) => !v)}
                aria-expanded={expanded}
                className="flex h-7 touch:h-9 w-full items-center rounded-md pl-9 pr-2 text-left text-xs text-muted hover:bg-fg/[0.05] hover:text-fg"
              >
                {expanded ? 'Show less' : `See all (${view.total})`}
              </button>
            </li>
          )}
        </ul>
      )}
    </div>
  );
}
