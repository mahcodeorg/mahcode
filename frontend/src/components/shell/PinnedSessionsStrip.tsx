import { clsx } from 'clsx';
import { Pin, X } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import type { SessionRecord } from '../../api/types';
import { sessionUiState } from '../../workspace/status';
import { AgentStatusMark } from '../workspace/AgentStatusMark';
import { EngineIcon, externalEngine } from '../ui/EngineIcon';

export const SESSION_DRAG_TYPE = 'application/x-mahcode-session-id';

export interface PinnedSessionsStripProps {
  sessions: readonly SessionRecord[];
  activeId: string | null;
  onOpen: (session: SessionRecord) => void;
  /** Pins an unpinned session / unpins a pinned one. */
  onTogglePin: (session: SessionRecord) => void;
}

/** Pinned sessions sorted by pin time (oldest first), archived ones excluded. */
export function pinnedSessions(sessions: readonly SessionRecord[]): SessionRecord[] {
  const time = (s: SessionRecord) => Date.parse(s.pinned_at ?? '') || 0;
  return sessions.filter((s) => s.pinned_at && !s.archived_at).sort((a, b) => time(a) - time(b));
}

/** Header strip of compact pinned-session chips; also a drop target that pins. */
export function PinnedSessionsStrip({ sessions, activeId, onOpen, onTogglePin }: PinnedSessionsStripProps) {
  const [over, setOver] = useState(false);
  const dragging = useSessionDragActive();
  const pinned = useMemo(() => pinnedSessions(sessions), [sessions]);
  const accepts = (e: React.DragEvent) => Array.from(e.dataTransfer.types).includes(SESSION_DRAG_TYPE);

  return (
    <div
      data-testid="pinned-strip"
      onDragOver={(e) => {
        if (!accepts(e)) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = 'move';
        setOver(true);
      }}
      onDragLeave={() => setOver(false)}
      onDrop={(e) => {
        setOver(false);
        const id = e.dataTransfer.getData(SESSION_DRAG_TYPE);
        if (!id) return;
        e.preventDefault();
        const session = sessions.find((s) => s.id === id);
        if (session && !session.pinned_at) onTogglePin(session);
      }}
      className={clsx(
        'hidden h-7 max-w-[50%] shrink items-center gap-1 overflow-x-auto rounded-md px-1 transition-colors md:flex',
        dragging ? 'min-w-[180px] border border-dashed border-muted' : '',
        over ? 'bg-fg/10 border-fg' : '',
      )}
    >
      {dragging && pinned.length === 0 ? (
        <span className="flex items-center gap-1 whitespace-nowrap px-1.5 text-[12px] text-muted">
          <Pin size={12} /> Drop here to pin
        </span>
      ) : null}
      {pinned.map((s) => (
        <PinnedChip key={s.id} session={s} active={s.id === activeId} onOpen={onOpen} onUnpin={onTogglePin} />
      ))}
    </div>
  );
}

function PinnedChip({
  session,
  active,
  onOpen,
  onUnpin,
}: {
  session: SessionRecord;
  active: boolean;
  onOpen: (s: SessionRecord) => void;
  onUnpin: (s: SessionRecord) => void;
}) {
  const title = session.title?.trim() || 'Untitled session';
  const state = sessionUiState({ status: session.status, attention: session.attention, unread: session.unread });
  const engine = externalEngine(session.agent, session.selected_model, session.title);
  return (
    <div
      role="button"
      tabIndex={0}
      title={title}
      data-active={active || undefined}
      onClick={() => onOpen(session)}
      onKeyDown={(e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          onOpen(session);
        }
      }}
      onMouseDown={(e) => {
        if (e.button === 1) {
          e.preventDefault();
          onUnpin(session);
        }
      }}
      className={clsx(
        'group/chip flex h-6 shrink-0 cursor-pointer items-center gap-1.5 rounded-md border px-1.5 text-[12px] transition-colors',
        active ? 'border-border bg-surface text-fg' : 'border-transparent text-muted hover:bg-fg/10 hover:text-fg',
      )}
    >
      {engine ? <EngineIcon engine={engine} className="h-3 w-3 shrink-0" /> : <AgentStatusMark state={state} size={12} />}
      <span className="max-w-[160px] truncate">{title}</span>
      <button
        type="button"
        aria-label={`Unpin ${title}`}
        onClick={(e) => {
          e.stopPropagation();
          onUnpin(session);
        }}
        className="hidden h-4 w-4 items-center justify-center rounded text-faint hover:text-fg group-hover/chip:inline-flex"
      >
        <X size={11} />
      </button>
    </div>
  );
}

/** True while a session row is being dragged anywhere in the window. */
function useSessionDragActive(): boolean {
  const [active, setActive] = useState(false);
  useEffect(() => {
    const start = (e: DragEvent) => {
      if (e.dataTransfer && Array.from(e.dataTransfer.types).includes(SESSION_DRAG_TYPE)) setActive(true);
    };
    const end = () => setActive(false);
    document.addEventListener('dragstart', start);
    document.addEventListener('dragend', end);
    document.addEventListener('drop', end);
    return () => {
      document.removeEventListener('dragstart', start);
      document.removeEventListener('dragend', end);
      document.removeEventListener('drop', end);
    };
  }, []);
  return active;
}
