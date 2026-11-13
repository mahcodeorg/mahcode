import { Check, ChevronDown, Globe, Search } from 'lucide-react';
import { useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { browserTimeZone, timeZoneList } from '../../lib/automations/zonedTime';
import { Popover } from '../ui/Popover';

const MAX_SHOWN = 200;

/** Searchable IANA time-zone picker (button + popover listbox). */
export function TimezoneSelect({ value, onChange, id }: { value: string; onChange: (zone: string) => void; id?: string }) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const triggerRef = useRef<HTMLButtonElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const zones = useMemo(() => timeZoneList(), []);
  const local = useMemo(() => browserTimeZone(), []);

  const matches = useMemo(() => {
    const term = query.trim().toLowerCase().replace(/\s+/g, '_');
    const list = term ? zones.filter((zone) => zone.toLowerCase().includes(term)) : zones;
    return list.slice(0, MAX_SHOWN);
  }, [zones, query]);

  const close = () => {
    setOpen(false);
    setQuery('');
  };
  const choose = (zone: string) => {
    onChange(zone);
    close();
    triggerRef.current?.focus();
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const options = [...(listRef.current?.querySelectorAll<HTMLButtonElement>('[role="option"]') ?? [])];
    if (event.key === 'Enter' && document.activeElement?.tagName === 'INPUT' && options[0]) {
      event.preventDefault();
      options[0].click();
      return;
    }
    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
    if (options.length === 0) return;
    event.preventDefault();
    const index = options.indexOf(document.activeElement as HTMLButtonElement);
    const next = event.key === 'ArrowDown' ? (index + 1) % options.length : index <= 0 ? options.length - 1 : index - 1;
    options[next]?.focus();
    options[next]?.scrollIntoView({ block: 'nearest' });
  };

  return (
    <>
      <button
        id={id}
        ref={triggerRef}
        type="button"
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={() => (open ? close() : setOpen(true))}
        className="flex min-h-[40px] w-full min-w-0 items-center gap-2 rounded-lg border border-border bg-surface px-3 text-left text-[14px] hover:bg-raised can-hover:min-h-[36px]"
      >
        <Globe className="h-4 w-4 shrink-0 text-muted" aria-hidden />
        <span className="min-w-0 flex-1 truncate">{value.replace(/_/g, ' ')}</span>
        {value === local && <span className="shrink-0 text-[12px] text-faint">Local</span>}
        <ChevronDown className="h-4 w-4 shrink-0 text-muted" aria-hidden />
      </button>
      {open && (
        <Popover anchorRef={triggerRef} onClose={close} side="down" align="start" width={320} label="Choose time zone">
          <div className="flex min-h-0 flex-1 flex-col" onKeyDown={onKeyDown}>
            <div className="relative shrink-0 border-b border-border p-2">
              <Search className="pointer-events-none absolute left-5 top-1/2 h-4 w-4 -translate-y-1/2 text-faint" aria-hidden />
              <input
                autoFocus
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Search time zones"
                aria-label="Search time zones"
                className="min-h-[40px] w-full rounded-lg bg-bg pl-9 pr-3 text-[16px] placeholder:text-faint focus:outline-none sm:text-sm"
              />
            </div>
            <div ref={listRef} role="listbox" aria-label="Time zones" className="scroll-thin min-h-0 flex-1 overflow-y-auto p-1">
              {matches.length === 0 && <p className="px-3 py-6 text-center text-sm text-muted">No matching time zone</p>}
              {matches.map((zone) => (
                <button
                  key={zone}
                  type="button"
                  role="option"
                  aria-selected={zone === value}
                  onClick={() => choose(zone)}
                  className="flex min-h-[40px] w-full items-center gap-2 rounded-lg px-3 text-left text-[13px] hover:bg-raised focus:bg-raised focus:outline-none can-hover:min-h-[32px]"
                >
                  <span className="min-w-0 flex-1 truncate">{zone.replace(/_/g, ' ')}</span>
                  {zone === local && <span className="text-[11px] text-faint">Local</span>}
                  {zone === value && <Check className="h-4 w-4 shrink-0 text-accent" aria-hidden />}
                </button>
              ))}
            </div>
          </div>
        </Popover>
      )}
    </>
  );
}
