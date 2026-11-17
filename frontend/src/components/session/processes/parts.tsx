import { Check, CircleHelp, X } from 'lucide-react';
import { createContext } from 'react';
import type { BackgroundProcess } from '../../../api/types';
import { processTone } from '../../../session/processModel';
import { AntigravityIcon } from '../../ui/AntigravityIcon';
import { ClaudeCodeIcon } from '../../ui/ClaudeCodeIcon';
import { Spinner } from '../../ui/primitives';

/** Spinner while running, check for exit 0, red × for failures/kills, muted ? when lost. */
export function ProcessGlyph({ process }: { process: BackgroundProcess }) {
  const tone = processTone(process);
  if (tone === 'running') return <Spinner className="h-3.5 w-3.5 text-accent" />;
  if (tone === 'success') return <Check className="h-3.5 w-3.5 shrink-0 text-success/80" aria-label="exited" />;
  if (tone === 'lost') return <CircleHelp className="h-3.5 w-3.5 shrink-0 text-faint" aria-label="lost" />;
  return <X className="h-3.5 w-3.5 shrink-0 text-danger" aria-label={process.status === 'killed' ? 'killed' : 'failed'} />;
}

const ENGINE_LABEL = { antigravity: 'Antigravity', claude_code: 'Claude Code' } as const;

/** Brand icon of the engine that owns the process; nothing for native shells. */
export function ProcessEngineIcon({ process, className = 'h-3.5 w-3.5' }: { process: BackgroundProcess; className?: string }) {
  if (process.engine === 'antigravity') return <AntigravityIcon className={className} />;
  if (process.engine === 'claude_code') return <ClaudeCodeIcon className={className} />;
  return null;
}

export function engineLabel(process: BackgroundProcess): string {
  return process.engine === 'native' ? 'mahcode' : ENGINE_LABEL[process.engine];
}

/** Lets transcript tool cards find the process their call started and open its log. */
export interface ProcessLinks {
  byCallId: (callId: string) => BackgroundProcess | undefined;
  open: (processId: string) => void;
}

export const ProcessLinkContext = createContext<ProcessLinks | null>(null);
