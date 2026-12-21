import { clsx } from 'clsx';
import { Minus, Plus, RotateCcw } from 'lucide-react';
import { useState } from 'react';
import { statusLabel, statusToneClass, type ChangeEntry, type ChangeScope } from './changesModel';

export interface SelectedChange {
  path: string;
  scope: ChangeScope;
}

/** Returns the repo-relative paths needed to unstage an entry (including `renamedFrom` for renames). */
export function unstagePathsForEntry(entry: Pick<ChangeEntry, 'path' | 'renamedFrom'>): string[] {
  return entry.renamedFrom ? [entry.path, entry.renamedFrom] : [entry.path];
}

export interface ChangesFileListProps {
  staged: ChangeEntry[];
  unstaged: ChangeEntry[];
  selected: SelectedChange | null;
  busy?: boolean;
  onSelect: (entry: ChangeEntry) => void;
  onStage: (paths: string[]) => void;
  onUnstage: (paths: string[]) => void;
  onDiscard: (paths: string[]) => void;
}

interface SectionProps {
  title: string;
  scope: ChangeScope;
  entries: ChangeEntry[];
  selected: SelectedChange | null;
  busy: boolean;
  onSelect: (entry: ChangeEntry) => void;
  onBulkAction: () => void;
  bulkLabel: string;
  onStage: (paths: string[]) => void;
  onUnstage: (paths: string[]) => void;
  onDiscard: (paths: string[]) => void;
}

function ChangeSection({
  title,
  scope,
  entries,
  selected,
  busy,
  onSelect,
  onBulkAction,
  bulkLabel,
  onStage,
  onUnstage,
  onDiscard,
}: SectionProps) {
  const [confirmDiscardPath, setConfirmDiscardPath] = useState<string | null>(null);

  if (entries.length === 0) return null;

  return (
    <section aria-label={title} className="border-b border-neutral-200 dark:border-white/[0.07]">
      <div className="flex items-center justify-between px-3 py-1.5 text-[11px] font-medium uppercase tracking-wider text-neutral-500 dark:text-neutral-400">
        <span>
          {title} ({entries.length})
        </span>
        <button
          type="button"
          disabled={busy}
          onClick={onBulkAction}
          className="rounded px-1.5 py-0.5 text-[11px] font-normal normal-case tracking-normal text-neutral-600 transition-colors hover:bg-neutral-200/70 hover:text-neutral-900 disabled:opacity-40 dark:text-neutral-300 dark:hover:bg-white/10 dark:hover:text-neutral-100"
        >
          {bulkLabel}
        </button>
      </div>

      <ul className="divide-y divide-neutral-100 dark:divide-white/[0.04]">
        {entries.map((entry) => {
          const isSelected = selected?.path === entry.path && selected?.scope === scope;
          const isConfirmingDiscard = scope === 'unstaged' && confirmDiscardPath === entry.path;

          return (
            <li
              key={`${scope}:${entry.path}`}
              className={clsx(
                'group flex items-center gap-1.5 px-2 py-1 text-[12px] transition-colors',
                isSelected
                  ? 'bg-neutral-200/80 text-neutral-950 dark:bg-white/10 dark:text-neutral-50'
                  : 'hover:bg-neutral-100 dark:hover:bg-white/[0.05]',
              )}
            >
              <button
                type="button"
                aria-pressed={isSelected}
                onClick={() => onSelect(entry)}
                className="flex min-w-0 flex-1 items-center gap-2 py-0.5 text-left"
              >
                <span
                  title={statusLabel(entry.code)}
                  className={clsx('w-3.5 shrink-0 text-center font-mono text-[11px] font-semibold', statusToneClass(entry.code))}
                >
                  {entry.code}
                </span>
                <span className="min-w-0 flex-1 truncate font-mono text-[12px]" title={entry.path}>
                  {entry.renamedFrom ? `${entry.renamedFrom} → ${entry.path}` : entry.path}
                </span>
              </button>

              {isConfirmingDiscard ? (
                <div className="flex shrink-0 items-center gap-1">
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => {
                      setConfirmDiscardPath(null);
                      onDiscard([entry.path]);
                    }}
                    className="rounded bg-red-600 px-1.5 py-0.5 text-[11px] font-medium text-white hover:bg-red-700 disabled:opacity-40"
                  >
                    Discard
                  </button>
                  <button
                    type="button"
                    onClick={() => setConfirmDiscardPath(null)}
                    className="rounded px-1.5 py-0.5 text-[11px] text-neutral-600 hover:bg-neutral-200 dark:text-neutral-300 dark:hover:bg-white/10"
                  >
                    Cancel
                  </button>
                </div>
              ) : (
                <div className="flex shrink-0 items-center gap-0.5 opacity-80 group-hover:opacity-100">
                  {scope === 'staged' ? (
                    <button
                      type="button"
                      disabled={busy}
                      title={`Unstage ${entry.path}`}
                      aria-label={`Unstage ${entry.path}`}
                      onClick={() => onUnstage(unstagePathsForEntry(entry))}
                      className="inline-flex h-6 w-6 items-center justify-center rounded text-neutral-600 hover:bg-neutral-200/80 hover:text-neutral-900 disabled:opacity-40 dark:text-neutral-400 dark:hover:bg-white/10 dark:hover:text-neutral-100"
                    >
                      <Minus size={13} />
                    </button>
                  ) : (
                    <>
                      <button
                        type="button"
                        disabled={busy}
                        title={`Stage ${entry.path}`}
                        aria-label={`Stage ${entry.path}`}
                        onClick={() => onStage([entry.path])}
                        className="inline-flex h-6 w-6 items-center justify-center rounded text-neutral-600 hover:bg-neutral-200/80 hover:text-neutral-900 disabled:opacity-40 dark:text-neutral-400 dark:hover:bg-white/10 dark:hover:text-neutral-100"
                      >
                        <Plus size={13} />
                      </button>
                      <button
                        type="button"
                        disabled={busy}
                        title={`Discard changes in ${entry.path}`}
                        aria-label={`Discard ${entry.path}`}
                        onClick={() => setConfirmDiscardPath(entry.path)}
                        className="inline-flex h-6 w-6 items-center justify-center rounded text-neutral-500 hover:bg-red-500/15 hover:text-red-600 disabled:opacity-40 dark:text-neutral-400 dark:hover:text-red-400"
                      >
                        <RotateCcw size={12} />
                      </button>
                    </>
                  )}
                </div>
              )}
            </li>
          );
        })}
      </ul>
    </section>
  );
}

/** Grouped Staged / Unstaged file list for the Changes tab (§7). */
export function ChangesFileList({
  staged,
  unstaged,
  selected,
  busy = false,
  onSelect,
  onStage,
  onUnstage,
  onDiscard,
}: ChangesFileListProps) {
  return (
    <div data-testid="changes-file-list">
      <ChangeSection
        title="Staged"
        scope="staged"
        entries={staged}
        selected={selected}
        busy={busy}
        onSelect={onSelect}
        onBulkAction={() => onUnstage(staged.flatMap(unstagePathsForEntry))}
        bulkLabel="Unstage all"
        onStage={onStage}
        onUnstage={onUnstage}
        onDiscard={onDiscard}
      />
      <ChangeSection
        title="Unstaged"
        scope="unstaged"
        entries={unstaged}
        selected={selected}
        busy={busy}
        onSelect={onSelect}
        onBulkAction={() => onStage(unstaged.map((e) => e.path))}
        bulkLabel="Stage all"
        onStage={onStage}
        onUnstage={onUnstage}
        onDiscard={onDiscard}
      />
    </div>
  );
}
