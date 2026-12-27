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
    <section aria-label={title} className="border-b border-border/60">
      <div className="flex items-center justify-between px-3 py-1.5 text-[11px] font-medium uppercase tracking-wider text-faint">
        <span>
          {title} ({entries.length})
        </span>
        <button
          type="button"
          disabled={busy}
          onClick={onBulkAction}
          className="inline-flex min-h-[44px] items-center rounded-md px-2 text-[11px] font-normal normal-case tracking-normal text-muted transition-colors hover:bg-fg/[0.06] hover:text-fg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/35 disabled:opacity-40 sm:min-h-[22px] sm:px-1.5"
        >
          {bulkLabel}
        </button>
      </div>

      <ul className="divide-y divide-fg/[0.04]">
        {entries.map((entry) => {
          const isSelected = selected?.path === entry.path && selected?.scope === scope;
          const isConfirmingDiscard = scope === 'unstaged' && confirmDiscardPath === entry.path;

          return (
            <li
              key={`${scope}:${entry.path}`}
              className={clsx(
                'group flex min-h-[44px] items-center gap-1.5 px-2 py-1 text-[12px] transition-colors sm:min-h-[30px]',
                isSelected
                  ? 'bg-fg/[0.08] text-fg'
                  : 'text-fg/90 hover:bg-fg/[0.05]',
              )}
            >
              <button
                type="button"
                aria-pressed={isSelected}
                onClick={() => onSelect(entry)}
                className="flex min-h-[44px] min-w-0 flex-1 items-center gap-2 rounded-md py-0.5 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/35 sm:min-h-0"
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
                    className="inline-flex min-h-[44px] items-center rounded-md bg-danger px-2 text-[11px] font-medium text-accent-fg transition-colors hover:bg-danger/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40 disabled:opacity-40 sm:min-h-[24px] sm:px-1.5"
                  >
                    Discard
                  </button>
                  <button
                    type="button"
                    onClick={() => setConfirmDiscardPath(null)}
                    className="inline-flex min-h-[44px] items-center rounded-md px-2 text-[11px] text-muted transition-colors hover:bg-fg/[0.07] hover:text-fg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/35 sm:min-h-[24px] sm:px-1.5"
                  >
                    Cancel
                  </button>
                </div>
              ) : (
                <div className="flex shrink-0 items-center gap-0.5 opacity-85 group-hover:opacity-100">
                  {scope === 'staged' ? (
                    <button
                      type="button"
                      disabled={busy}
                      title={`Unstage ${entry.path}`}
                      aria-label={`Unstage ${entry.path}`}
                      onClick={() => onUnstage(unstagePathsForEntry(entry))}
                      className="inline-flex h-11 w-11 items-center justify-center rounded-md text-faint transition-colors hover:bg-fg/[0.08] hover:text-fg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/35 disabled:opacity-40 sm:h-6 sm:w-6"
                    >
                      <Minus size={13} aria-hidden />
                    </button>
                  ) : (
                    <>
                      <button
                        type="button"
                        disabled={busy}
                        title={`Stage ${entry.path}`}
                        aria-label={`Stage ${entry.path}`}
                        onClick={() => onStage([entry.path])}
                        className="inline-flex h-11 w-11 items-center justify-center rounded-md text-faint transition-colors hover:bg-fg/[0.08] hover:text-fg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/35 disabled:opacity-40 sm:h-6 sm:w-6"
                      >
                        <Plus size={13} aria-hidden />
                      </button>
                      <button
                        type="button"
                        disabled={busy}
                        title={`Discard changes in ${entry.path}`}
                        aria-label={`Discard ${entry.path}`}
                        onClick={() => setConfirmDiscardPath(entry.path)}
                        className="inline-flex h-11 w-11 items-center justify-center rounded-md text-faint transition-colors hover:bg-danger/10 hover:text-danger focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/35 disabled:opacity-40 sm:h-6 sm:w-6"
                      >
                        <RotateCcw size={12} aria-hidden />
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
