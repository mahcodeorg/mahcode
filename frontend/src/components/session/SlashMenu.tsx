import { clsx } from 'clsx';
import { useEffect, useRef, type RefObject } from 'react';
import type { CommandSuggestion } from '../../lib/commands';
import { Popover } from '../ui/Popover';

/** Floating slash-command suggestions above the composer (TUI CommandSuggestionsWidget). */
export function SlashMenu({
  anchorRef,
  matches,
  selected,
  onHover,
  onPick,
  onClose,
}: {
  anchorRef: RefObject<HTMLElement | null>;
  matches: CommandSuggestion[];
  selected: number;
  onHover: (index: number) => void;
  onPick: (suggestion: CommandSuggestion) => void;
  onClose: () => void;
}) {
  const listRef = useRef<HTMLUListElement>(null);

  useEffect(() => {
    listRef.current?.querySelector<HTMLElement>(`[data-index="${selected}"]`)?.scrollIntoView({ block: 'nearest' });
  }, [selected]);

  return (
    <Popover anchorRef={anchorRef} onClose={onClose} side="up" align="start" maxHeight={320} sheetOnMobile={false} matchAnchorWidth label="Commands">
      <ul ref={listRef} id="slash-menu" role="listbox" aria-label="Slash commands" className="scroll-thin min-h-0 flex-1 overflow-y-auto p-1">
        {matches.length === 0 && <li className="px-3 py-3 text-sm text-muted">No matching command</li>}
        {matches.map((s, index) => (
          <li
            key={s.command}
            id={`slash-${s.command.slice(1)}`}
            data-index={index}
            role="option"
            aria-selected={index === selected}
            // Keep focus in the composer textarea while picking.
            onPointerDown={(e) => e.preventDefault()}
            onMouseDown={(e) => e.preventDefault()}
            // Only real pointer movement selects: a menu appearing under a resting
            // cursor must not move the highlight (Enter would run that row).
            onPointerMove={() => index !== selected && onHover(index)}
            onClick={() => onPick(s)}
            className={clsx(
              'flex min-h-[40px] cursor-pointer items-baseline gap-3 rounded-lg px-3 py-2',
              index === selected ? 'bg-accent/10' : 'hover:bg-raised',
            )}
          >
            <span className={clsx('shrink-0 font-mono text-[13px]', index === selected ? 'text-accent' : 'text-fg')}>
              {s.command}
              {s.prefillOnEnter && <span className="text-faint"> on|off</span>}
            </span>
            <span className="min-w-0 truncate text-[13px] text-muted">{s.description}</span>
            {s.aliases.length > 0 && (
              <span className="ml-auto hidden shrink-0 font-mono text-[11px] text-faint sm:inline">{s.aliases.join(' ')}</span>
            )}
          </li>
        ))}
      </ul>
      <div className="hidden shrink-0 border-t border-border px-3 py-1.5 text-[11px] text-faint sm:block">
        ↑↓ navigate · Tab complete · Enter run · Esc close
      </div>
    </Popover>
  );
}
