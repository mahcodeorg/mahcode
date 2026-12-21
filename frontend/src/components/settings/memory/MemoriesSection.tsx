import { clsx } from 'clsx';
import { ChevronRight, Folder, Globe, Plus, Search, X } from 'lucide-react';
import { useMemo, useState } from 'react';
import type { CreateMemoryInput, MemoryKind, MemoryRecord, MemoryScope } from '../../../api/memoryTypes';
import type { ProjectRecord } from '../../../api/types';
import { Button, Spinner } from '../../ui/primitives';
import {
  MEMORY_KINDS,
  MEMORY_STATUS_FILTERS,
  type MemoriesFilterState,
  type MemoryStatusFilter,
} from './memoryState';
import { GROUP_PREVIEW_COUNT, groupMemories, visibleMemories } from './memoryGroups';
import { MemoryRow } from './MemoryRow';

function toggled(set: Set<string>, key: string): Set<string> {
  const next = new Set(set);
  if (!next.delete(key)) next.add(key);
  return next;
}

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

  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const groups = useMemo(() => groupMemories(memories, projects), [memories, projects]);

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
        <div className="space-y-4">
          {groups.map((group) => {
            const isCollapsed = collapsed.has(group.key);
            const isExpanded = expanded.has(group.key);
            const rows = visibleMemories(group, isExpanded);
            return (
              <div key={group.key} className="overflow-hidden rounded-xl border border-border bg-bg/40" data-memory-group={group.key}>
                <button
                  type="button"
                  aria-expanded={!isCollapsed}
                  onClick={() => setCollapsed((prev) => toggled(prev, group.key))}
                  className="flex w-full items-center gap-2 bg-raised/40 px-3.5 py-2 text-left text-xs transition-colors hover:bg-raised/70"
                >
                  <ChevronRight className={clsx('h-3.5 w-3.5 text-muted transition-transform', !isCollapsed && 'rotate-90')} aria-hidden />
                  {group.projectId ? <Folder className="h-3.5 w-3.5 text-muted" aria-hidden /> : <Globe className="h-3.5 w-3.5 text-muted" aria-hidden />}
                  <span className="min-w-0 flex-1 truncate font-medium text-fg">{group.label}</span>
                  <span className="rounded-full bg-raised px-1.5 py-0.5 text-[11px] text-muted">{group.memories.length}</span>
                </button>
                {!isCollapsed && (
                  <div className="divide-y divide-border border-t border-border">
                    {rows.map((memory) => (
                      <MemoryRow
                        key={memory.id}
                        memory={memory}
                        onTogglePin={onTogglePin}
                        onEditContent={onEditContent}
                        onReject={onReject}
                        onDelete={onDelete}
                      />
                    ))}
                    {group.memories.length > GROUP_PREVIEW_COUNT && (
                      <button
                        type="button"
                        onClick={() => setExpanded((prev) => toggled(prev, group.key))}
                        className="w-full px-3.5 py-2 text-left text-xs text-muted transition-colors hover:text-fg"
                      >
                        {isExpanded ? 'Show fewer' : `Show all ${group.memories.length}`}
                      </button>
                    )}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
