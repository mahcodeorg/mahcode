import { clsx } from 'clsx';
import { Terminal } from 'lucide-react';
import { useState } from 'react';
import type { BackgroundProcess } from '../../../api/types';
import { commandLabel, lastLogLine, processListView, processMeta, processStatusText, processTone } from '../../../session/processModel';
import { ProcessEngineIcon, ProcessGlyph, engineLabel } from '../processes/parts';
import { readProcessesOpen, writeProcessesOpen } from '../../../session/overviewModel';
import { useNow } from '../tools/SubagentRow';
import { OverviewRow } from './parts';

/** What the overview card needs to show background processes. */
export interface ProcessesOverview {
  list: BackgroundProcess[];
  /** Latest output tail per process id (live events). */
  tails: Record<string, string>;
  onOpen: (processId: string) => void;
}

function ProcessRow({ process, tail, now, onOpen }: { process: BackgroundProcess; tail: string | undefined; now: number; onOpen: () => void }) {
  const tone = processTone(process);
  const command = commandLabel(process.command);
  const last = lastLogLine(tail);
  const engine = process.engine !== 'native';
  return (
    <li>
      <button
        type="button"
        onClick={onOpen}
        title={process.command}
        aria-label={`${command}, ${processStatusText(process)}${engine ? `, ${engineLabel(process)}` : ''}, open log`}
        className="flex w-full items-start gap-2.5 rounded-md py-1 pl-2.5 pr-2 text-left hover:bg-fg/[0.05] focus-visible:bg-fg/[0.07] focus-visible:outline-none touch:py-1.5"
      >
        <span className="flex h-5 w-4 shrink-0 items-center justify-center">
          <ProcessGlyph process={process} />
        </span>
        <span className="min-w-0 flex-1">
          <span className="flex items-center gap-2">
            <span className={clsx('min-w-0 flex-1 truncate font-mono text-xs leading-5', tone === 'lost' ? 'text-faint' : 'text-fg/90')}>{command}</span>
            {engine && <ProcessEngineIcon process={process} className="h-3 w-3" />}
            <span className={clsx('shrink-0 text-xs tabular-nums', tone === 'failed' ? 'text-danger/90' : 'text-faint')}>{processMeta(process, now)}</span>
          </span>
          {last && <span className="block truncate font-mono text-[11px] leading-4 text-faint">{last}</span>}
        </span>
      </button>
    </li>
  );
}

function browserStorage(): Storage | null {
  try {
    return typeof localStorage === 'undefined' ? null : localStorage;
  } catch {
    return null;
  }
}

/**
 * Background processes the session's agent started, as a disclosure that
 * starts collapsed. Open: running ones first (live elapsed), then the newest
 * finished ones; a row opens the log viewer. Hidden while the session has none.
 */
export function ProcessesSection({ data, defaultOpen }: { data: ProcessesOverview; defaultOpen?: boolean }) {
  const [open, setOpen] = useState(() => defaultOpen ?? readProcessesOpen(browserStorage()));
  const [expanded, setExpanded] = useState(false);
  const view = processListView(data.list, expanded);
  const now = useNow(open && view.running > 0);
  if (view.total === 0) return null;
  const failed = data.list.filter((p) => processTone(p) === 'failed').length;

  const toggle = () => {
    writeProcessesOpen(browserStorage(), !open);
    setOpen(!open);
  };

  const meta = (
    <>
      <span className="rounded-full bg-fg/10 px-1.5 text-[11px] font-medium leading-[18px] text-muted tabular-nums">{view.total}</span>
      {view.running > 0 && (
        <span className="flex items-center gap-1 text-accent tabular-nums" title={`${view.running} running`}>
          <span className="pulse-dot h-1.5 w-1.5 rounded-full bg-accent" aria-hidden />
          {open ? `${view.running} running` : view.running}
        </span>
      )}
      {failed > 0 && (
        <span className="flex items-center gap-1 text-danger tabular-nums" title={`${failed} failed`}>
          <span className="h-1.5 w-1.5 rounded-full bg-danger" aria-hidden />
          {failed}
        </span>
      )}
    </>
  );

  return (
    <div>
      <OverviewRow icon={<Terminal className="h-4 w-4" />} label="Background processes" meta={meta} onClick={toggle} expanded={open} />
      {open && (
        <ul className="scroll-thin max-h-72 overflow-y-auto pb-0.5" aria-label="Background processes">
          {view.rows.map((process) => (
            <ProcessRow key={process.id} process={process} tail={data.tails[process.id]} now={now} onOpen={() => data.onOpen(process.id)} />
          ))}
          {view.hasMore && (
            <li>
              <button
                type="button"
                onClick={() => setExpanded((v) => !v)}
                aria-expanded={expanded}
                className="flex h-7 touch:h-9 w-full items-center rounded-md pl-9 pr-2 text-left text-xs text-muted hover:bg-fg/[0.05] hover:text-fg"
              >
                {expanded ? 'Show less' : `See all (${view.total})`}
              </button>
            </li>
          )}
        </ul>
      )}
    </div>
  );
}
