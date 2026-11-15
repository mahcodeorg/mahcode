import { CalendarClock, Menu, PanelLeftOpen, Square } from 'lucide-react';
import { useEffect, useState, type ReactNode } from 'react';
import type { ModelInfo } from '../../api/types';
import { formatDuration } from '../../lib/format';
import { AntigravityIcon } from '../ui/AntigravityIcon';
import { IconButton } from '../ui/primitives';
import { ModelPicker } from './ModelPicker';
import { ReasoningPicker } from './ReasoningPicker';

export interface AutomationLink {
  name: string;
  onOpen: () => void;
}

function Elapsed({ since }: { since: number }) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  return <>{formatDuration(now - since)}</>;
}

export function SessionHeader({
  title,
  running,
  turnStartedAt,
  activeSubagents,
  telemetry,
  overview,
  models,
  model,
  onModelChange,
  onStop,
  onOpenMenu,
  onExpandSidebar,
  automation,
  agent,
}: {
  title: string;
  agent?: string | null;
  running: boolean;
  turnStartedAt: number | null;
  activeSubagents: number;
  /** Context meter chip that opens the telemetry panel. */
  telemetry?: ReactNode;
  /** Session overview button (narrow layouts; wide ones float the card instead). */
  overview?: ReactNode;
  models: ModelInfo[];
  model: string | null;
  onModelChange: (id: string) => void;
  onStop: () => void;
  onOpenMenu: () => void;
  onExpandSidebar?: () => void;
  /** Set for sessions created by an automation run: "Run of <name>", links back. */
  automation?: AutomationLink | null;
}) {
  return (
    <header className="pt-safe relative z-header shrink-0 border-b border-border bg-bg">
      <div className="flex min-h-[56px] items-center gap-1 px-2 sm:px-3">
        <IconButton label="Open menu" onClick={onOpenMenu} className="lg:hidden">
          <Menu className="h-5 w-5" />
        </IconButton>
        {onExpandSidebar && (
          <IconButton label="Show sidebar" onClick={onExpandSidebar} className="hidden lg:inline-flex">
            <PanelLeftOpen className="h-5 w-5" />
          </IconButton>
        )}
        <div className="min-w-0 flex-1 px-1">
          <div className="flex items-center gap-1.5 min-w-0">
            {(agent?.toLowerCase().includes('antigravity') || model?.toLowerCase().includes('antigravity') || title.toLowerCase().includes('antigravity')) && (
              <AntigravityIcon className="h-4 w-4 shrink-0" />
            )}
            <h1 className="truncate text-[15px] font-semibold">{title}</h1>
          </div>
          <div className="flex items-center gap-2 truncate text-xs text-muted">
            {running || activeSubagents > 0 ? (
              <span className="flex items-center gap-1.5 text-accent">
                <span className="pulse-dot h-1.5 w-1.5 rounded-full bg-accent" />
                {running ? 'Running' : 'Working'} {turnStartedAt !== null && <Elapsed since={turnStartedAt} />}
                {activeSubagents > 0 && <span>({activeSubagents} subagent{activeSubagents > 1 ? 's' : ''})</span>}
              </span>
            ) : (
              <span>Idle</span>
            )}
            {automation && (
              <button
                type="button"
                onClick={automation.onOpen}
                className="inline-flex min-w-0 items-center gap-1 rounded px-1 text-muted hover:bg-raised hover:text-fg"
                title="Open the automation that started this session"
              >
                <CalendarClock className="h-3 w-3 shrink-0" aria-hidden />
                <span className="truncate">Run of {automation.name}</span>
              </button>
            )}
          </div>
        </div>
        {overview}
        {telemetry}
        <div className="hidden items-center gap-1.5 md:flex">
          <ModelPicker models={models} value={model} onChange={onModelChange} placement="down" className="max-w-[220px]" />
          <ReasoningPicker models={models} value={model} onChange={onModelChange} placement="down" />
        </div>
        {running && (
          <IconButton label="Stop" onClick={onStop}>
            <Square className="h-4 w-4 fill-current" />
          </IconButton>
        )}
      </div>
    </header>
  );
}
