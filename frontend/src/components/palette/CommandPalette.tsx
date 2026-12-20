import { Search } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';

export type PaletteSection = 'workspaces' | 'sessions' | 'projects' | 'actions';

export interface PaletteItem {
  id: string;
  section: PaletteSection;
  label: string;
  detail?: string;
  keywords?: string;
  onSelect: (openInSplit: boolean) => void;
}

export interface CommandPaletteProps {
  open: boolean;
  items: readonly PaletteItem[];
  onClose: () => void;
  initialQuery?: string;
}

const SECTION_LABELS: Record<PaletteSection, string> = {
  workspaces: 'Workspaces',
  sessions: 'Sessions',
  projects: 'Projects',
  actions: 'Actions',
};

const SECTION_ORDER: readonly PaletteSection[] = [
  'workspaces',
  'sessions',
  'projects',
  'actions',
];

/** Small zero-dependency fuzzy substring matcher returning a score (higher is better) or `null`. */
export function fuzzyScore(query: string, text: string): number | null {
  const q = query.trim().toLowerCase();
  if (!q) return 0;
  const target = text.toLowerCase();
  const exact = target.indexOf(q);
  if (exact >= 0) {
    return 100 - exact;
  }
  let qi = 0;
  let score = 0;
  let streak = 0;
  for (let ti = 0; ti < target.length && qi < q.length; ti++) {
    if (target[ti] === q[qi]) {
      qi++;
      streak++;
      score += streak;
    } else {
      streak = 0;
    }
  }
  return qi === q.length ? score : null;
}

/** Filter and rank palette items; a leading `>` restricts results to actions (§5.4). */
export function filterPaletteItems(
  items: readonly PaletteItem[],
  rawQuery: string,
): PaletteItem[] {
  const trimmed = rawQuery.trimStart();
  const actionsOnly = trimmed.startsWith('>');
  const query = actionsOnly ? trimmed.slice(1).trim() : trimmed;

  const scored: { item: PaletteItem; score: number }[] = [];
  for (const item of items) {
    if (actionsOnly && item.section !== 'actions') continue;
    const hay = `${item.label} ${item.detail ?? ''} ${item.keywords ?? ''}`;
    const score = fuzzyScore(query, hay);
    if (score !== null) {
      scored.push({ item, score });
    }
  }
  scored.sort((a, b) => b.score - a.score);
  return scored.map((entry) => entry.item);
}

/** Zero-dependency ⌘K command palette modal (§5.4). */
export function CommandPalette({
  open,
  items,
  onClose,
  initialQuery = '',
}: CommandPaletteProps) {
  const [query, setQuery] = useState(initialQuery);
  const [activeIndex, setActiveIndex] = useState(0);

  useEffect(() => {
    if (open) {
      setQuery(initialQuery);
      setActiveIndex(0);
    }
  }, [open, initialQuery]);

  const filtered = useMemo(() => filterPaletteItems(items, query), [items, query]);

  if (!open) return null;

  const safeIndex = filtered.length === 0 ? -1 : Math.min(activeIndex, filtered.length - 1);

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Command palette"
      onClick={onClose}
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/40 pt-[12vh] px-4"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-xl overflow-hidden rounded-xl border border-neutral-200 bg-white shadow-[0_10px_24px_rgb(0_0_0_/_0.18)] dark:border-white/10 dark:bg-[#171717]"
      >
        <div className="flex items-center gap-2 border-b border-neutral-200 px-3 py-2.5 dark:border-white/[0.07]">
          <Search size={15} className="shrink-0 text-neutral-400" />
          <input
            type="text"
            autoFocus
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setActiveIndex(0);
            }}
            onKeyDown={(e) => {
              if (e.key === 'Escape') {
                e.preventDefault();
                onClose();
              } else if (e.key === 'ArrowDown') {
                e.preventDefault();
                if (filtered.length > 0) setActiveIndex((i) => (i + 1) % filtered.length);
              } else if (e.key === 'ArrowUp') {
                e.preventDefault();
                if (filtered.length > 0) {
                  setActiveIndex((i) => (i - 1 + filtered.length) % filtered.length);
                }
              } else if (e.key === 'Enter' && safeIndex >= 0) {
                const chosen = filtered[safeIndex];
                if (chosen) {
                  e.preventDefault();
                  chosen.onSelect(Boolean(e.metaKey || e.ctrlKey));
                  onClose();
                }
              }
            }}
            placeholder="Jump to workspace, session, or type > for actions…"
            className="w-full bg-transparent text-[13px] text-neutral-900 placeholder:text-neutral-400 focus:outline-none dark:text-neutral-100 dark:placeholder:text-neutral-500"
          />
        </div>

        <div className="max-h-[50vh] overflow-y-auto p-1.5">
          {filtered.length === 0 ? (
            <div className="px-3 py-6 text-center text-[12px] text-neutral-500">
              No matches found.
            </div>
          ) : (
            SECTION_ORDER.map((section) => {
              const sectionItems = filtered
                .map((item, idx) => ({ item, idx }))
                .filter(({ item }) => item.section === section);
              if (sectionItems.length === 0) return null;
              return (
                <div key={section} className="mb-1 last:mb-0">
                  <div className="px-2 py-1 text-[10px] font-medium uppercase tracking-wide text-neutral-400 dark:text-neutral-500">
                    {SECTION_LABELS[section]}
                  </div>
                  {sectionItems.map(({ item, idx }) => (
                    <button
                      key={item.id}
                      type="button"
                      onClick={(e) => {
                        item.onSelect(Boolean(e.metaKey || e.ctrlKey));
                        onClose();
                      }}
                      className={[
                        'flex w-full items-center justify-between gap-2 rounded-md px-2.5 py-1.5 text-left text-[13px]',
                        idx === safeIndex
                          ? 'bg-neutral-200/80 text-neutral-950 dark:bg-[#353535] dark:text-neutral-100'
                          : 'text-neutral-700 hover:bg-neutral-100 dark:text-neutral-300 dark:hover:bg-white/5',
                      ].join(' ')}
                    >
                      <span className="truncate">{item.label}</span>
                      {item.detail ? (
                        <span className="shrink-0 truncate font-mono text-[11px] text-neutral-400 dark:text-neutral-500">
                          {item.detail}
                        </span>
                      ) : null}
                    </button>
                  ))}
                </div>
              );
            })
          )}
        </div>
      </div>
    </div>
  );
}
