import { clsx } from 'clsx';
import { Plug } from 'lucide-react';
import { useState, type ReactNode } from 'react';
import type { McpServerStatus } from '../../../api/types';
import { mcpListView, type McpKind, type McpRow } from '../../../session/overviewModel';
import { OverviewRow } from './parts';

const DOT: Record<McpKind, string> = {
  connected: 'bg-success',
  connecting: 'bg-warn pulse-dot',
  blocked: 'bg-warn',
  failed: 'bg-danger',
  disabled: 'bg-faint/60',
};

const KIND_LABEL: Record<McpKind, string> = {
  connected: 'Connected',
  connecting: 'Connecting',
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
        className="flex h-7 touch:h-9 w-full items-center gap-2.5 rounded-md pl-2.5 pr-2 text-left hover:bg-raised/70 focus-visible:bg-raised focus-visible:outline-none"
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
        <div className="mb-1 ml-9 mr-2 space-y-0.5 rounded-md bg-raised/60 px-2 py-1.5 text-xs">
          <p className={clsx('break-words', row.kind === 'failed' ? 'text-danger' : 'text-muted')}>{row.detail || KIND_LABEL[row.kind]}</p>
          <p className="text-faint">
            Source: <span className="text-muted">{row.source}</span>
          </p>
        </div>
      )}
    </li>
  );
}

/**
 * MCP servers configured for the session's project: up to four enabled
 * servers as compact status rows, "See all (N)" expands inline to every
 * server (disabled ones included); a row click shows its full status/error.
 */
export function McpSection({
  data,
  loading,
  error,
  onRetry,
}: {
  data: McpServerStatus[] | null;
  loading: boolean;
  error: string | null;
  onRetry: () => void;
}) {
  const [expanded, setExpanded] = useState(false);
  const [openName, setOpenName] = useState<string | null>(null);
  const view = mcpListView(data ?? [], expanded);

  const meta: ReactNode =
    data && view.total > 0 ? (
      <span className="tabular-nums text-faint">
        {view.connected}/{view.enabled} connected
      </span>
    ) : null;

  return (
    <div>
      <OverviewRow icon={<Plug className="h-4 w-4" />} label="MCP servers" meta={meta} />
      <ul className="pb-0.5" aria-label="MCP servers">
        {!data && loading && (
          <li className="flex h-7 items-center gap-2.5 pl-2.5 pr-2 text-faint">
            <span className="flex w-4 shrink-0 justify-center">
              <McpDot kind="connecting" />
            </span>
            Connecting…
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
            <button type="button" onClick={onRetry} className="shrink-0 rounded px-1 text-xs text-muted hover:bg-raised hover:text-fg">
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
              className="flex h-7 touch:h-9 w-full items-center rounded-md pl-9 pr-2 text-left text-xs text-muted hover:bg-raised/70 hover:text-fg"
            >
              {expanded ? 'Show less' : `See all (${view.total})`}
            </button>
          </li>
        )}
      </ul>
    </div>
  );
}
