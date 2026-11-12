import { Menu, PanelLeftOpen, Square } from 'lucide-react';
import { useEffect, useState } from 'react';
import type { ModelInfo, TokenUsage } from '../../api/types';
import { formatDuration, formatTokens } from '../../lib/format';
import { IconButton } from '../ui/primitives';
import { ModelPicker } from './ModelPicker';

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
  usage,
  lastInputTokens,
  activeSubagents,
  models,
  model,
  onModelChange,
  onStop,
  onOpenMenu,
  onExpandSidebar,
}: {
  title: string;
  running: boolean;
  turnStartedAt: number | null;
  usage: TokenUsage;
  lastInputTokens: number | null;
  activeSubagents: number;
  models: ModelInfo[];
  model: string | null;
  onModelChange: (id: string) => void;
  onStop: () => void;
  onOpenMenu: () => void;
  onExpandSidebar?: () => void;
}) {
  const contextWindow = models.find((m) => m.id === model)?.contextWindowTokens;
  const total = usage.input_tokens + usage.output_tokens;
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
          <h1 className="truncate text-[15px] font-semibold">{title}</h1>
          <div className="flex items-center gap-2 truncate text-xs text-muted">
            {running ? (
              <span className="flex items-center gap-1.5 text-accent">
                <span className="pulse-dot h-1.5 w-1.5 rounded-full bg-accent" />
                Running {turnStartedAt !== null && <Elapsed since={turnStartedAt} />}
              </span>
            ) : (
              <span>Idle</span>
            )}
            {activeSubagents > 0 && <span>· {activeSubagents} subagent{activeSubagents > 1 ? 's' : ''}</span>}
            {total > 0 && (
              <span className="hidden sm:inline" title={`in ${usage.input_tokens} · out ${usage.output_tokens} · cache ${usage.cache_read_tokens}`}>
                · {formatTokens(total)} tokens
              </span>
            )}
            {lastInputTokens !== null && contextWindow && (
              <span className="hidden sm:inline">· {Math.round((lastInputTokens / contextWindow) * 100)}% ctx</span>
            )}
          </div>
        </div>
        <ModelPicker models={models} value={model} onChange={onModelChange} placement="down" className="hidden max-w-[220px] md:block" />
        {running && (
          <IconButton label="Stop" onClick={onStop}>
            <Square className="h-4 w-4 fill-current" />
          </IconButton>
        )}
      </div>
    </header>
  );
}
