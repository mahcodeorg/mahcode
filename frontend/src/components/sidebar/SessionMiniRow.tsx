import type { SessionRecord } from '../../api/types';
import { sessionUiState } from '../../workspace/status';
import { AgentStatusMark } from '../workspace/AgentStatusMark';

export interface SessionMiniRowProps {
  session: SessionRecord;
  selected?: boolean;
  showModel?: boolean;
  indented?: boolean;
  onSelect?: (sessionId: string) => void;
  nowMs?: number;
}

export function formatShortAge(iso: string, nowMs: number = Date.now()): string {
  const parsed = Date.parse(iso);
  if (Number.isNaN(parsed)) return '';
  const diffSec = Math.max(0, Math.floor((nowMs - parsed) / 1000));
  if (diffSec < 60) return 'now';
  const mins = Math.floor(diffSec / 60);
  if (mins < 60) return `${mins}m`;
  const hours = Math.floor(mins / 60);
  if (hours < 24) return `${hours}h`;
  const days = Math.floor(hours / 24);
  return `${days}d`;
}

function shortModelLabel(model?: string | null): string | null {
  if (!model) return null;
  const slash = model.lastIndexOf('/');
  return slash >= 0 ? model.slice(slash + 1) : model;
}

/** Compact session row nested under a `WorkspaceCard` (§5.2). */
export function SessionMiniRow({
  session,
  selected = false,
  showModel = true,
  indented = false,
  onSelect,
  nowMs,
}: SessionMiniRowProps) {
  const state = sessionUiState({
    status: session.status,
    attention: session.attention,
    unread: session.unread,
  });
  const title = session.title?.trim() || 'Untitled session';
  const model = showModel ? shortModelLabel(session.selected_model) : null;
  const age = formatShortAge(session.updated_at, nowMs);

  return (
    <button
      type="button"
      draggable
      onDragStart={(e) => {
        e.dataTransfer.setData('application/x-mahcode-session-id', session.id);
        e.dataTransfer.effectAllowed = 'move';
      }}
      onClick={(e) => {
        e.stopPropagation();
        onSelect?.(session.id);
      }}
      className={[
        'flex w-full items-center gap-2 rounded-md px-1.5 py-1 text-left text-[12px] transition-colors',
        indented ? 'pl-5' : '',
        selected
          ? 'bg-neutral-200/80 text-neutral-950 dark:bg-white/10 dark:text-neutral-100'
          : 'text-neutral-700 hover:bg-neutral-200/50 dark:text-neutral-300 dark:hover:bg-white/5',
      ]
        .filter(Boolean)
        .join(' ')}
    >
      <AgentStatusMark state={state} size={13} />
      <span className="min-w-0 flex-1 truncate">{title}</span>
      {model ? (
        <span className="shrink-0 truncate rounded bg-neutral-200/70 px-1 font-mono text-[10px] text-neutral-600 max-w-[84px] dark:bg-white/10 dark:text-neutral-400">
          {model}
        </span>
      ) : null}
      {age ? (
        <span className="shrink-0 text-[10px] text-neutral-400 dark:text-neutral-500">
          {age}
        </span>
      ) : null}
    </button>
  );
}
