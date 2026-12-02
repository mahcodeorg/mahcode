import { clsx } from 'clsx';
import { Ban, Check, Pencil, Pin, Plus, Search, Trash2, X } from 'lucide-react';
import { useState } from 'react';
import type { CreateMemoryInput, MemoryKind, MemoryRecord, MemoryScope } from '../../../api/memoryTypes';
import type { ProjectRecord } from '../../../api/types';
import { relativeTime } from '../../../lib/format';
import { Button, IconButton, Spinner } from '../../ui/primitives';
import {
  MEMORY_KINDS,
  MEMORY_KIND_LABELS,
  MEMORY_STATUS_FILTERS,
  projectNameFor,
  type MemoriesFilterState,
  type MemoryStatusFilter,
} from './memoryState';

const selectClass =
  'min-h-[34px] rounded-lg border border-border bg-surface px-2.5 text-xs text-fg focus:border-accent focus:outline-none';

export interface MemoriesSectionProps {
  memories: MemoryRecord[];
  projects: ProjectRecord[];
  filter: MemoriesFilterState;
  loading: boolean;
  error: string | null;
  onFilterChange: (patch: Partial<MemoriesFilterState>) => void;
  onAdd: (input: CreateMemoryInput) => Promise<boolean>;
  onTogglePin: (memory: MemoryRecord) => Promise<void>;
  onEditContent: (id: string, content: string) => Promise<boolean>;
  onReject: (id: string) => Promise<void>;
  onDelete: (id: string) => Promise<void>;
}

export function MemoriesSection({
  memories,
  projects,
  filter,
  loading,
  error,
  onFilterChange,
  onAdd,
  onTogglePin,
  onEditContent,
  onReject,
  onDelete,
}: MemoriesSectionProps) {
  const [adding, setAdding] = useState(false);
  const [newContent, setNewContent] = useState('');
  const [newKind, setNewKind] = useState<MemoryKind>('user_preference');
  const [newScope, setNewScope] = useState<MemoryScope>('global');
  const [newProjectId, setNewProjectId] = useState(projects[0]?.id ?? '');
  const [submitting, setSubmitting] = useState(false);

  const [editingId, setEditingId] = useState<string | null>(null);
  const [editDraft, setEditDraft] = useState('');
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);

  const handleCreate = async () => {
    const content = newContent.trim();
    if (!content) return;
    if (newScope === 'project' && !newProjectId) return;
    setSubmitting(true);
    try {
      const ok = await onAdd({
        content,
        kind: newKind,
        scope: newScope,
        project_id: newScope === 'project' ? newProjectId : null,
      });
      if (ok) {
        setNewContent('');
        setAdding(false);
      }
    } finally {
      setSubmitting(false);
    }
  };

  const handleSaveEdit = async (id: string) => {
    const trimmed = editDraft.trim();
    if (!trimmed) return;
    setBusyId(id);
    try {
      const ok = await onEditContent(id, trimmed);
      if (ok) setEditingId(null);
    } finally {
      setBusyId(null);
    }
  };

  const runRowAction = async (id: string, fn: () => Promise<void>) => {
    setBusyId(id);
    try {
      await fn();
    } finally {
      setBusyId(null);
    }
  };

  return (
    <section className="space-y-3" aria-label="Stored memories">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <h3 className="text-xs font-medium text-fg">Memories</h3>
          {loading && <Spinner className="h-3.5 w-3.5 text-muted" />}
        </div>
        <Button
          variant="secondary"
          className="min-h-[32px] px-2.5 text-xs"
          onClick={() => setAdding((v) => !v)}
          aria-expanded={adding}
        >
          {adding ? <X className="h-3.5 w-3.5" aria-hidden /> : <Plus className="h-3.5 w-3.5" aria-hidden />}
          <span>{adding ? 'Cancel' : 'Add memory'}</span>
        </Button>
      </div>

      {adding && (
        <div className="space-y-2.5 rounded-xl border border-border bg-bg/40 p-3.5">
          <textarea
            aria-label="New memory content"
            rows={2}
            placeholder="e.g. Always run cargo clippy before committing..."
            className="w-full rounded-lg border border-border bg-surface px-3 py-2 text-sm text-fg placeholder:text-faint focus:border-accent focus:outline-none"
            value={newContent}
            onChange={(e) => setNewContent(e.target.value)}
          />
          <div className="flex flex-wrap items-center gap-2">
            <select
              aria-label="New memory kind"
              className={selectClass}
              value={newKind}
              onChange={(e) => setNewKind(e.target.value as MemoryKind)}
            >
              {MEMORY_KINDS.map((k) => (
                <option key={k.value} value={k.value}>
                  {k.label}
                </option>
              ))}
            </select>
            <select
              aria-label="New memory scope"
              className={selectClass}
              value={newScope}
              onChange={(e) => setNewScope(e.target.value as MemoryScope)}
            >
              <option value="global">Global</option>
              <option value="project" disabled={projects.length === 0}>
                Project
              </option>
            </select>
            {newScope === 'project' && (
              <select
                aria-label="New memory project"
                className={selectClass}
                value={newProjectId}
                onChange={(e) => setNewProjectId(e.target.value)}
              >
                {projects.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
              </select>
            )}
            <Button
              variant="primary"
              className="ml-auto min-h-[34px] px-3 text-xs"
              disabled={!newContent.trim() || submitting || (newScope === 'project' && !newProjectId)}
              onClick={handleCreate}
            >
              {submitting ? <Spinner className="h-3.5 w-3.5" /> : null}
              <span>Save memory</span>
            </Button>
          </div>
        </div>
      )}

      {/* Filter bar */}
      <div className="flex flex-wrap items-center gap-2">
        <div className="relative min-w-[160px] flex-1">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-muted" aria-hidden />
          <input
            type="search"
            aria-label="Search memories"
            placeholder="Search memories…"
            className="min-h-[34px] w-full rounded-lg border border-border bg-surface pr-2.5 pl-8 text-xs text-fg placeholder:text-faint focus:border-accent focus:outline-none"
            value={filter.q}
            onChange={(e) => onFilterChange({ q: e.target.value })}
          />
        </div>

        <select
          aria-label="Filter by scope"
          className={selectClass}
          value={filter.scope}
          onChange={(e) => onFilterChange({ scope: e.target.value as 'all' | MemoryScope, projectId: '' })}
        >
          <option value="all">All scopes</option>
          <option value="global">Global</option>
          <option value="project">Project</option>
        </select>

        {filter.scope === 'project' && projects.length > 0 && (
          <select
            aria-label="Filter by project"
            className={selectClass}
            value={filter.projectId}
            onChange={(e) => onFilterChange({ projectId: e.target.value })}
          >
            <option value="">All projects</option>
            {projects.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
        )}

        <select
          aria-label="Filter by kind"
          className={selectClass}
          value={filter.kind}
          onChange={(e) => onFilterChange({ kind: e.target.value as 'all' | MemoryKind })}
        >
          <option value="all">All kinds</option>
          {MEMORY_KINDS.map((k) => (
            <option key={k.value} value={k.value}>
              {k.label}
            </option>
          ))}
        </select>

        <select
          aria-label="Filter by status"
          className={selectClass}
          value={filter.status}
          onChange={(e) => onFilterChange({ status: e.target.value as MemoryStatusFilter })}
        >
          {MEMORY_STATUS_FILTERS.map((s) => (
            <option key={s.value} value={s.value}>
              {s.label}
            </option>
          ))}
        </select>
      </div>

      {error && (
        <div role="alert" className="rounded-lg border border-danger/40 bg-danger/10 px-3 py-2 text-xs text-danger">
          {error}
        </div>
      )}

      {!loading && memories.length === 0 ? (
        <div className="rounded-xl border border-dashed border-border bg-bg/30 px-4 py-6 text-center text-xs text-muted">
          No memories match this view. Memories are created automatically by nightly reflection or saved by agents as
          you work.
        </div>
      ) : (
        <div className="divide-y divide-border rounded-xl border border-border bg-bg/40">
          {memories.map((memory) => {
            const isEditing = editingId === memory.id;
            const isConfirmDelete = confirmDeleteId === memory.id;
            const isBusy = busyId === memory.id;
            const isPinned = memory.status === 'pinned';

            return (
              <div key={memory.id} className="space-y-2 p-3.5">
                {isEditing ? (
                  <div className="space-y-2">
                    <textarea
                      aria-label="Edit memory content"
                      rows={2}
                      className="w-full rounded-lg border border-border bg-surface px-2.5 py-1.5 text-sm text-fg focus:border-accent focus:outline-none"
                      value={editDraft}
                      onChange={(e) => setEditDraft(e.target.value)}
                    />
                    <div className="flex items-center justify-end gap-1.5">
                      <Button variant="ghost" className="min-h-[30px] px-2.5 text-xs" onClick={() => setEditingId(null)}>
                        Cancel
                      </Button>
                      <Button
                        variant="primary"
                        className="min-h-[30px] px-2.5 text-xs"
                        disabled={!editDraft.trim() || isBusy}
                        onClick={() => handleSaveEdit(memory.id)}
                      >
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
                        label={isPinned ? 'Unpin memory' : 'Pin memory'}
                        className={clsx('h-8 w-8', isPinned && 'text-accent')}
                        disabled={isBusy}
                        onClick={() => runRowAction(memory.id, () => onTogglePin(memory))}
                      >
                        <Pin className="h-3.5 w-3.5" aria-hidden />
                      </IconButton>
                      <IconButton
                        label="Edit memory"
                        className="h-8 w-8"
                        disabled={isBusy}
                        onClick={() => {
                          setEditingId(memory.id);
                          setEditDraft(memory.content);
                        }}
                      >
                        <Pencil className="h-3.5 w-3.5" aria-hidden />
                      </IconButton>
                      {memory.status !== 'rejected' && (
                        <IconButton
                          label="Reject memory (won't be relearned)"
                          className="h-8 w-8"
                          disabled={isBusy}
                          onClick={() => runRowAction(memory.id, () => onReject(memory.id))}
                        >
                          <Ban className="h-3.5 w-3.5" aria-hidden />
                        </IconButton>
                      )}
                      {isConfirmDelete ? (
                        <div className="flex items-center gap-1 pl-1">
                          <Button
                            variant="danger"
                            className="min-h-[28px] px-2 text-[11px]"
                            disabled={isBusy}
                            onClick={() =>
                              runRowAction(memory.id, async () => {
                                await onDelete(memory.id);
                                setConfirmDeleteId(null);
                              })
                            }
                          >
                            Confirm
                          </Button>
                          <Button
                            variant="ghost"
                            className="min-h-[28px] px-1.5 text-[11px]"
                            onClick={() => setConfirmDeleteId(null)}
                          >
                            Cancel
                          </Button>
                        </div>
                      ) : (
                        <IconButton
                          label="Delete memory"
                          className="h-8 w-8 hover:text-danger"
                          disabled={isBusy}
                          onClick={() => setConfirmDeleteId(memory.id)}
                        >
                          <Trash2 className="h-3.5 w-3.5" aria-hidden />
                        </IconButton>
                      )}
                    </div>
                  </div>
                )}

                <div className="flex flex-wrap items-center gap-1.5 text-[11px] text-muted">
                  <span className="rounded-md bg-raised px-1.5 py-0.5 font-medium text-fg">
                    {MEMORY_KIND_LABELS[memory.kind]}
                  </span>
                  <span className="rounded-md border border-border px-1.5 py-0.5">
                    {memory.scope === 'global' ? 'Global' : projectNameFor(memory.project_id, projects)}
                  </span>
                  {isPinned && (
                    <span className="rounded-md bg-accent/15 px-1.5 py-0.5 font-medium text-accent">Pinned</span>
                  )}
                  {memory.status === 'rejected' && (
                    <span className="rounded-md bg-danger/15 px-1.5 py-0.5 font-medium text-danger">Rejected</span>
                  )}
                  {memory.status === 'superseded' && (
                    <span className="rounded-md bg-raised px-1.5 py-0.5 text-muted">Superseded</span>
                  )}
                  <span>{Math.round(memory.confidence * 100)}%</span>
                  <span>· {memory.confirm_count}×</span>
                  <span className="capitalize">· {memory.source}</span>
                  <span title={memory.last_confirmed_at}>· {relativeTime(memory.last_confirmed_at)}</span>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
