import { clsx } from 'clsx';
import { Bot, Sparkles } from 'lucide-react';
import { useEffect, useRef, type RefObject } from 'react';
import type { MentionItem } from '../../lib/mentions';
import { Popover } from '../ui/Popover';
import type { MentionCatalogState } from './useMentionMenu';

const SECTION_TITLE: Record<MentionItem['kind'], string> = { skill: 'Skills', agent: 'Agents' };

export const mentionOptionId = (item: MentionItem) => `mention-${item.kind}-${item.name}`;

/** Floating `@` suggestions above the composer (TUI SkillSuggestionsWidget), grouped by kind. */
export function MentionMenu({
  anchorRef,
  catalog,
  matches,
  selected,
  onHover,
  onPick,
  onClose,
}: {
  anchorRef: RefObject<HTMLElement>;
  catalog: MentionCatalogState;
  matches: MentionItem[];
  selected: number;
  onHover: (index: number) => void;
  onPick: (item: MentionItem) => void;
  onClose: () => void;
}) {
  const listRef = useRef<HTMLUListElement>(null);

  useEffect(() => {
    listRef.current?.querySelector<HTMLElement>(`[data-index="${selected}"]`)?.scrollIntoView({ block: 'nearest' });
  }, [selected]);

  const empty =
    catalog.status === 'error'
      ? catalog.message
      : catalog.status === 'ready'
        ? 'No matching skill or agent'
        : 'Loading skills…';

  return (
    <Popover anchorRef={anchorRef} onClose={onClose} side="up" align="start" maxHeight={320} sheetOnMobile={false} matchAnchorWidth label="Mentions">
      <ul ref={listRef} id="mention-menu" role="listbox" aria-label="Skills and agents" className="scroll-thin min-h-0 flex-1 overflow-y-auto p-1">
        {matches.length === 0 && <li className="px-3 py-3 text-sm text-muted">{empty}</li>}
        {matches.map((item, index) => {
          const header = index === 0 || matches[index - 1]!.kind !== item.kind;
          const Icon = item.kind === 'skill' ? Sparkles : Bot;
          return (
            <li key={`${item.kind}:${item.name}`} role="presentation">
              {header && (
                <div role="presentation" className="px-3 pb-1 pt-2 text-[11px] font-medium uppercase tracking-wide text-faint">
                  {SECTION_TITLE[item.kind]}
                </div>
              )}
              <div
                id={mentionOptionId(item)}
                data-index={index}
                role="option"
                aria-selected={index === selected}
                // Keep focus (and the caret) in the composer while picking.
                onPointerDown={(e) => e.preventDefault()}
                onMouseDown={(e) => e.preventDefault()}
                onPointerMove={() => index !== selected && onHover(index)}
                onClick={() => onPick(item)}
                className={clsx(
                  'flex min-h-[40px] cursor-pointer items-center gap-2.5 rounded-lg px-3 py-2',
                  index === selected ? 'bg-accent/10' : 'hover:bg-raised',
                )}
              >
                <Icon className={clsx('h-3.5 w-3.5 shrink-0', index === selected ? 'text-accent' : 'text-faint')} aria-hidden />
                <span className={clsx('shrink-0 font-mono text-[13px]', index === selected ? 'text-accent' : 'text-fg')}>@{item.name}</span>
                <span className="min-w-0 flex-1 truncate text-[13px] text-muted">{item.description}</span>
                <span className="hidden shrink-0 text-[11px] text-faint sm:inline">{item.source}</span>
              </div>
            </li>
          );
        })}
      </ul>
      <div className="hidden shrink-0 border-t border-border px-3 py-1.5 text-[11px] text-faint sm:block">
        ↑↓ navigate · Enter/Tab insert · Esc close
      </div>
    </Popover>
  );
}
