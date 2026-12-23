import { useNow } from '../../../lib/useNow';
import { clsx } from 'clsx';
import { Ban, Check, Pencil, Pin, Trash2 } from 'lucide-react';
import { useState } from 'react';
import type { MemoryRecord } from '../../../api/memoryTypes';
import { relativeTime } from '../../../lib/format';
import { Button, IconButton } from '../../ui/primitives';
import { MEMORY_KIND_LABELS } from './memoryState';

export interface MemoryRowProps {
  memory: MemoryRecord;
  onTogglePin: (memory: MemoryRecord) => Promise<void>;
  onEditContent: (id: string, content: string) => Promise<boolean>;
  onReject: (id: string) => Promise<void>;
  onDelete: (id: string) => Promise<void>;
}

/** One memory with view / edit / pin / reject / delete (delete confirms inline). */
export function MemoryRow({ memory, onTogglePin, onEditContent, onReject, onDelete }: MemoryRowProps) {
  const now = useNow();
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState('');
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [busy, setBusy] = useState(false);
  const pinned = memory.status === 'pinned';

  const run = async (fn: () => Promise<void>) => {
    setBusy(true);
    try {
      await fn();
    } finally {
      setBusy(false);
    }
  };

  const saveEdit = () => {
    const trimmed = draft.trim();
    if (!trimmed) return;
    void run(async () => {
      if (await onEditContent(memory.id, trimmed)) setEditing(false);
    });
  };

  return (
    <div className="space-y-2 p-3.5">
      {editing ? (
        <div className="space-y-2">
          <textarea
            aria-label="Edit memory content"
            rows={3}
            className="w-full rounded-lg border border-border bg-surface px-2.5 py-1.5 text-sm text-fg focus:border-accent focus:outline-none"
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
          />
          <div className="flex items-center justify-end gap-1.5">
            <Button variant="ghost" className="min-h-[30px] px-2.5 text-xs" onClick={() => setEditing(false)}>
              Cancel
            </Button>
            <Button variant="primary" className="min-h-[30px] px-2.5 text-xs" disabled={!draft.trim() || busy} onClick={saveEdit}>
              <Check className="h-3.5 w-3.5" aria-hidden />
              <span>Save</span>
            </Button>
          </div>
        </div>
      ) : (
        <div className="flex items-start justify-between gap-2">
          <p className="min-w-0 flex-1 break-words text-sm text-fg">{memory.content}</p>
          <div className="flex shrink-0 items-center gap-0.5">
            <IconButton
              label={pinned ? 'Unpin memory' : 'Pin memory'}
              className={clsx('h-8 w-8', pinned && 'text-accent')}
              disabled={busy}
              onClick={() => void run(() => onTogglePin(memory))}
            >
              <Pin className="h-3.5 w-3.5" aria-hidden />
            </IconButton>
            <IconButton
              label="Edit memory"
              className="h-8 w-8"
              disabled={busy}
              onClick={() => {
                setEditing(true);
                setDraft(memory.content);
              }}
            >
              <Pencil className="h-3.5 w-3.5" aria-hidden />
            </IconButton>
            {memory.status !== 'rejected' && (
              <IconButton
                label="Reject memory (won't be relearned)"
                className="h-8 w-8"
                disabled={busy}
                onClick={() => void run(() => onReject(memory.id))}
              >
                <Ban className="h-3.5 w-3.5" aria-hidden />
              </IconButton>
            )}
            {confirmDelete ? (
              <div className="flex items-center gap-1 pl-1">
                <Button
                  variant="danger"
                  className="min-h-[28px] px-2 text-[11px]"
                  disabled={busy}
                  onClick={() => void run(() => onDelete(memory.id))}
                >
                  Confirm
                </Button>
                <Button variant="ghost" className="min-h-[28px] px-1.5 text-[11px]" onClick={() => setConfirmDelete(false)}>
                  Cancel
                </Button>
              </div>
            ) : (
              <IconButton label="Delete memory" className="h-8 w-8 hover:text-danger" disabled={busy} onClick={() => setConfirmDelete(true)}>
                <Trash2 className="h-3.5 w-3.5" aria-hidden />
              </IconButton>
            )}
          </div>
        </div>
      )}

      <div className="flex flex-wrap items-center gap-1.5 text-[11px] text-muted">
        <span className="rounded-md bg-raised px-1.5 py-0.5 font-medium text-fg">{MEMORY_KIND_LABELS[memory.kind]}</span>
        {pinned && <span className="rounded-md bg-accent/15 px-1.5 py-0.5 font-medium text-accent">Pinned</span>}
        {memory.status === 'rejected' && <span className="rounded-md bg-danger/15 px-1.5 py-0.5 font-medium text-danger">Rejected</span>}
        {memory.status === 'superseded' && <span className="rounded-md bg-raised px-1.5 py-0.5 text-muted">Superseded</span>}
        <span>{Math.round(memory.confidence * 100)}%</span>
        <span>· {memory.confirm_count}×</span>
        <span className="capitalize">· {memory.source}</span>
        <span title={memory.last_confirmed_at}>· {relativeTime(memory.last_confirmed_at, now)}</span>
      </div>
    </div>
  );
}
