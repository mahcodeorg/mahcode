import { clsx } from 'clsx';
import { Bot, File, Folder, Sparkles } from 'lucide-react';
import { useEffect, useRef, type RefObject } from 'react';
import type { MentionItem } from '../../lib/mentions';
import { Popover } from '../ui/Popover';
import type { MentionCatalogState } from './useMentionMenu';

type MentionSection = 'skill' | 'agent' | 'files';

const SECTION_TITLE: Record<MentionSection, string> = {
  skill: 'Skills',
  agent: 'Agents',
  files: 'Files',
};

const sectionOf = (kind: MentionItem['kind']): MentionSection =>
  kind === 'file' || kind === 'dir' ? 'files' : kind;

const iconForKind = (kind: MentionItem['kind']) => {
  switch (kind) {
    case 'skill':
      return Sparkles;
    case 'agent':
      return Bot;
    case 'dir':
      return Folder;
    case 'file':
      return File;
  }
};

function splitDisplayPath(path: string, isDir: boolean): { dirPart: string; baseName: string } {
  const trimmed = isDir && path.endsWith('/') ? path.slice(0, -1) : path;
  const slash = trimmed.lastIndexOf('/');
  if (slash < 0) return { dirPart: '', baseName: path };
  return { dirPart: path.slice(0, slash + 1), baseName: path.slice(slash + 1) };
}

export const mentionOptionId = (item: MentionItem) =>
  item.kind === 'file' || item.kind === 'dir'
    ? `mention-file-${item.kind}-${encodeURIComponent(item.name)}`
    : `mention-${item.kind}-${item.name}`;

/** Floating `@` suggestions above the composer (TUI SkillSuggestionsWidget), grouped by section. */
export function MentionMenu({
  anchorRef,
  catalog,
  matches,
  selected,
  onHover,
  onPick,
  onClose,
}: {
  anchorRef: RefObject<HTMLElement | null>;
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
      : catalog.status === 'loading'
        ? 'Loading skills…'
        : 'No matching skill, agent, or file';

  return (
    <Popover anchorRef={anchorRef} onClose={onClose} side="up" align="start" maxHeight={320} sheetOnMobile={false} matchAnchorWidth label="Mentions">
      <ul ref={listRef} id="mention-menu" role="listbox" aria-label="Skills, agents, and files" className="scroll-thin min-h-0 flex-1 overflow-y-auto p-1">
        {matches.length === 0 && <li className="px-3 py-3 text-sm text-muted">{empty}</li>}
        {matches.map((item, index) => {
          const section = sectionOf(item.kind);
          const header = index === 0 || sectionOf(matches[index - 1]!.kind) !== section;
          const Icon = iconForKind(item.kind);
          const isFile = section === 'files';
          const { dirPart, baseName } = isFile
            ? splitDisplayPath(item.name, item.kind === 'dir')
            : { dirPart: '', baseName: item.name };

          return (
            <li key={`${item.kind}:${item.name}`} role="presentation">
              {header && (
                <div role="presentation" className="px-3 pb-1 pt-2 text-[11px] font-medium uppercase tracking-wide text-faint">
                  {SECTION_TITLE[section]}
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
                {isFile ? (
                  <span className="flex min-w-0 flex-1 items-baseline overflow-hidden font-mono text-[13px]">
                    {dirPart && (
                      <span className="min-w-0 truncate text-left text-muted" style={{ direction: 'rtl' }}>
                        <bdi dir="ltr">{dirPart}</bdi>
                      </span>
                    )}
                    <span
                      className={clsx(
                        'shrink-0 font-medium',
                        !dirPart && 'min-w-0 truncate',
                        index === selected ? 'text-accent' : 'text-fg',
                      )}
                    >
                      {baseName}
                    </span>
                  </span>
                ) : (
                  <>
                    <span className={clsx('shrink-0 font-mono text-[13px]', index === selected ? 'text-accent' : 'text-fg')}>@{item.name}</span>
                    <span className="min-w-0 flex-1 truncate text-[13px] text-muted">{item.description}</span>
                    {item.source && <span className="hidden shrink-0 text-[11px] text-faint sm:inline">{item.source}</span>}
                  </>
                )}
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
