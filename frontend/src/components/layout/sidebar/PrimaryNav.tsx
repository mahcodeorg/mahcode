import { clsx } from 'clsx';
import { Search, X } from 'lucide-react';
import { useEffect, useRef, type KeyboardEvent } from 'react';
import type { PrimaryNavId, PrimaryNavItem } from './navItems';

/** Shared look for compact sidebar nav rows (primary nav, Settings). */
export const navRowClass =
  'flex min-h-[40px] w-full min-w-0 items-center gap-2.5 rounded-md px-2.5 text-left text-[13px] text-fg/90 transition-colors hover:bg-raised hover:text-fg can-hover:min-h-[30px]';

export function PrimaryNav({
  items,
  searching,
  query,
  onQuery,
  onCloseSearch,
  activeId,
}: {
  items: PrimaryNavItem[];
  /** The search entry is expanded into an input. */
  searching: boolean;
  query: string;
  onQuery: (query: string) => void;
  onCloseSearch: () => void;
  /** Destination currently shown in the main pane (highlighted). */
  activeId?: PrimaryNavId | null;
}) {
  return (
    <ul className="space-y-px" aria-label="Primary">
      {items.map((item) =>
        item.id === 'search' && searching ? (
          <li key={item.id}>
            <SearchInput query={query} onQuery={onQuery} onClose={onCloseSearch} />
          </li>
        ) : (
          <li key={item.id}>
            <button
              type="button"
              className={clsx(navRowClass, activeId === item.id && 'bg-raised text-fg')}
              aria-current={activeId === item.id ? 'page' : undefined}
              onClick={item.onClick}
            >
              <item.icon className="h-4 w-4 shrink-0 text-muted" aria-hidden />
              <span className="truncate">{item.label}</span>
            </button>
          </li>
        ),
      )}
    </ul>
  );
}

function SearchInput({ query, onQuery, onClose }: { query: string; onQuery: (query: string) => void; onClose: () => void }) {
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => ref.current?.focus(), []);

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    onClose();
  };

  return (
    <div className="relative flex min-h-[40px] items-center rounded-md bg-raised can-hover:min-h-[30px]">
      <Search className="pointer-events-none absolute left-2.5 h-4 w-4 text-muted" aria-hidden />
      <input
        ref={ref}
        className="h-full min-h-[40px] w-full bg-transparent pl-[34px] pr-8 text-[16px] text-fg placeholder:text-faint focus:outline-none can-hover:min-h-[30px] sm:text-[13px] [&::-webkit-search-cancel-button]:hidden"
        placeholder="Search sessions"
        value={query}
        onChange={(e) => onQuery(e.target.value)}
        onKeyDown={onKeyDown}
        onBlur={() => {
          if (!query.trim()) onClose();
        }}
        type="search"
        aria-label="Search sessions"
      />
      <button
        type="button"
        aria-label="Close search"
        title="Close search"
        // Keep focus in the input so blur does not race the click.
        onMouseDown={(event) => event.preventDefault()}
        onClick={onClose}
        className="absolute right-1 inline-flex h-8 w-8 items-center justify-center rounded text-muted hover:text-fg can-hover:h-6 can-hover:w-6"
      >
        <X className="h-3.5 w-3.5" />
      </button>
    </div>
  );
}
