import { Check, X } from 'lucide-react';
import type {
  SidebarGroupBy,
  SidebarPrefs,
  SidebarSessionFilter,
  SidebarSort,
} from '../../api/uiState';

export interface SidebarOptionsMenuProps {
  open: boolean;
  prefs: SidebarPrefs;
  onChange: (patch: Partial<SidebarPrefs>) => void;
  onClose?: () => void;
}

const GROUP_BY_OPTIONS: readonly { value: SidebarGroupBy; label: string }[] = [
  { value: 'project', label: 'Project' },
  { value: 'status', label: 'Status' },
  { value: 'none', label: 'None' },
];

const SORT_OPTIONS: readonly { value: SidebarSort; label: string }[] = [
  { value: 'smart', label: 'Smart' },
  { value: 'recent', label: 'Recent' },
  { value: 'name', label: 'Name' },
  { value: 'manual', label: 'Manual' },
];

const FILTER_OPTIONS: readonly { value: SidebarSessionFilter; label: string }[] = [
  { value: 'all', label: 'All' },
  { value: 'active', label: 'Active' },
  { value: 'unread', label: 'Unread' },
];

type SidebarToggleKey =
  | 'show_archived'
  | 'show_external_worktrees'
  | 'show_empty_primary'
  | 'show_models';

const TOGGLE_OPTIONS: readonly { key: SidebarToggleKey; label: string }[] = [
  { key: 'show_archived', label: 'Show archived' },
  { key: 'show_external_worktrees', label: 'Show external worktrees' },
  { key: 'show_empty_primary', label: 'Show empty primary' },
  { key: 'show_models', label: 'Show models' },
];

const SECTION_LABEL_CLASS =
  'px-2 pb-1 text-[10px] font-semibold tracking-wider text-neutral-500 uppercase dark:text-neutral-400';

const ITEM_CLASS =
  'flex w-full items-center justify-between gap-2 rounded-md px-2 py-1 text-left text-[12px] text-neutral-700 transition-colors hover:bg-neutral-100 hover:text-neutral-900 dark:text-neutral-300 dark:hover:bg-white/[0.06] dark:hover:text-neutral-100';

/**
 * Popover menu for sidebar grouping, sorting, filtering, and visibility toggles (§5.2).
 */
export function SidebarOptionsMenu({
  open,
  prefs,
  onChange,
  onClose,
}: SidebarOptionsMenuProps) {
  if (!open) return null;

  return (
    <div
      role="menu"
      aria-label="Sidebar options"
      onKeyDown={(e) => {
        if (e.key === 'Escape' && onClose) {
          e.preventDefault();
          onClose();
        }
      }}
      className="w-60 overflow-hidden rounded-xl border border-neutral-200 bg-white py-2 shadow-[0_10px_24px_rgb(0_0_0_/_0.14)] select-none dark:border-white/10 dark:bg-[#171717]"
    >
      <div className="flex items-center justify-between border-b border-neutral-200/80 px-3 pb-1.5 dark:border-white/[0.07]">
        <span className="text-[12px] font-semibold text-neutral-900 dark:text-neutral-100">
          Display options
        </span>
        {onClose ? (
          <button
            type="button"
            aria-label="Close options"
            onClick={onClose}
            className="rounded p-0.5 text-neutral-400 hover:bg-neutral-100 hover:text-neutral-700 dark:text-neutral-500 dark:hover:bg-white/5 dark:hover:text-neutral-200"
          >
            <X size={12} />
          </button>
        ) : null}
      </div>

      <div className="px-1.5 pt-2">
        <div className={SECTION_LABEL_CLASS}>Group by</div>
        <div className="space-y-0.5">
          {GROUP_BY_OPTIONS.map((option) => {
            const selected = prefs.group_by === option.value;
            return (
              <button
                key={option.value}
                type="button"
                role="menuitemradio"
                aria-checked={selected}
                onClick={() => onChange({ group_by: option.value })}
                className={ITEM_CLASS}
              >
                <span className={selected ? 'font-medium text-neutral-900 dark:text-neutral-100' : ''}>
                  {option.label}
                </span>
                {selected ? <Check size={13} className="shrink-0 text-neutral-700 dark:text-neutral-200" /> : null}
              </button>
            );
          })}
        </div>
      </div>

      <div className="mt-2 border-t border-neutral-200/70 px-1.5 pt-2 dark:border-white/[0.06]">
        <div className={SECTION_LABEL_CLASS}>Sort</div>
        <div className="space-y-0.5">
          {SORT_OPTIONS.map((option) => {
            const selected = prefs.sort === option.value;
            return (
              <button
                key={option.value}
                type="button"
                role="menuitemradio"
                aria-checked={selected}
                onClick={() => onChange({ sort: option.value })}
                className={ITEM_CLASS}
              >
                <span className={selected ? 'font-medium text-neutral-900 dark:text-neutral-100' : ''}>
                  {option.label}
                </span>
                {selected ? <Check size={13} className="shrink-0 text-neutral-700 dark:text-neutral-200" /> : null}
              </button>
            );
          })}
        </div>
      </div>

      <div className="mt-2 border-t border-neutral-200/70 px-1.5 pt-2 dark:border-white/[0.06]">
        <div className={SECTION_LABEL_CLASS}>Filter</div>
        <div className="space-y-0.5">
          {FILTER_OPTIONS.map((option) => {
            const selected = prefs.filter === option.value;
            return (
              <button
                key={option.value}
                type="button"
                role="menuitemradio"
                aria-checked={selected}
                onClick={() => onChange({ filter: option.value })}
                className={ITEM_CLASS}
              >
                <span className={selected ? 'font-medium text-neutral-900 dark:text-neutral-100' : ''}>
                  {option.label}
                </span>
                {selected ? <Check size={13} className="shrink-0 text-neutral-700 dark:text-neutral-200" /> : null}
              </button>
            );
          })}
        </div>
      </div>

      <div className="mt-2 border-t border-neutral-200/70 px-1.5 pt-2 dark:border-white/[0.06]">
        <div className={SECTION_LABEL_CLASS}>Show</div>
        <div className="space-y-0.5">
          {TOGGLE_OPTIONS.map((option) => {
            const checked = prefs[option.key];
            return (
              <button
                key={option.key}
                type="button"
                role="menuitemcheckbox"
                aria-checked={checked}
                onClick={() => onChange({ [option.key]: !checked })}
                className={ITEM_CLASS}
              >
                <span className="truncate">{option.label}</span>
                {checked ? <Check size={13} className="shrink-0 text-neutral-700 dark:text-neutral-200" /> : null}
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
}
