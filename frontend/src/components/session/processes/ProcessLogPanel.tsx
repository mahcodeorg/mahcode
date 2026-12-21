import { clsx } from 'clsx';
import { Check, Copy, Square, Terminal, X } from 'lucide-react';
import type { RefObject } from 'react';
import type { BackgroundProcess } from '../../../api/types';
import { formatDuration } from '../../../lib/format';
import { cleanLog, commandLabel, processElapsedMs, processStatusText, processTone } from '../../../session/processModel';
import { IconButton, Spinner } from '../../ui/primitives';
import { ProcessEngineIcon, ProcessGlyph, engineLabel } from './parts';

export interface LogView {
  text: string | null;
  truncated: boolean;
  loading: boolean;
  error: string | null;
}

export type KillPhase = 'idle' | 'confirm' | 'killing';

export interface ProcessLogPanelProps {
  process: BackgroundProcess;
  now: number;
  log: LogView;
  kill: { phase: KillPhase; error: string | null };
  copied: boolean;
  panelRef?: RefObject<HTMLDivElement | null>;
  logRef?: RefObject<HTMLPreElement | null>;
  onScroll?: () => void;
  onClose: () => void;
  onCopy: () => void;
  onRetry: () => void;
  onKillRequest: () => void;
  onKillConfirm: () => void;
  onKillCancel: () => void;
}

/** True when the kill action applies (native process still running). */
export const canKill = (p: BackgroundProcess): boolean => p.killable && p.status === 'running';

const smallButton =
  'inline-flex h-8 items-center gap-1.5 rounded-md px-2.5 text-xs font-medium transition-colors disabled:cursor-not-allowed disabled:opacity-50 touch:h-10';

function KillControls({ phase, onRequest, onConfirm, onCancel }: { phase: KillPhase; onRequest: () => void; onConfirm: () => void; onCancel: () => void }) {
  if (phase === 'idle') {
    return (
      <button type="button" onClick={onRequest} className={clsx(smallButton, 'text-danger hover:bg-danger/10')}>
        <Square className="h-3 w-3 fill-current" /> Kill
      </button>
    );
  }
  return (
    <span className="flex items-center gap-1" role="group" aria-label="Confirm kill">
      <span className="hidden text-xs text-muted sm:inline">Stop this process?</span>
      <button type="button" onClick={onConfirm} disabled={phase === 'killing'} className={clsx(smallButton, 'bg-danger text-white hover:bg-danger/90')}>
        {phase === 'killing' ? <Spinner className="h-3 w-3" /> : <Square className="h-3 w-3 fill-current" />}
        {phase === 'killing' ? 'Killing…' : 'Kill process'}
      </button>
      <button type="button" onClick={onCancel} disabled={phase === 'killing'} className={clsx(smallButton, 'text-muted hover:bg-raised hover:text-fg')}>
        Cancel
      </button>
    </span>
  );
}

/**
 * Presentational log drawer (no portal, no data hooks) so it renders in tests:
 * header with command and status, a scrollable monospace log, copy and kill.
 */
export function ProcessLogPanel(props: ProcessLogPanelProps) {
  const { process, now, log, kill, copied } = props;
  const command = commandLabel(process.command);
  const elapsed = processElapsedMs(process, now);
  const tone = processTone(process);
  const text = log.text === null ? null : cleanLog(log.text);

  return (
    <div className="fixed inset-0 z-modal flex justify-end" role="dialog" aria-modal="true" aria-label={`Background process log: ${command}`} data-process-id={process.id}>
      <button type="button" aria-label="Close process log" className="absolute inset-0 hidden cursor-default bg-black/40 md:block" onClick={props.onClose} />
      <div
        ref={props.panelRef}
        tabIndex={-1}
        className="relative flex h-full w-full flex-col bg-bg shadow-2xl outline-none md:w-[min(760px,92vw)] md:border-l md:border-border"
      >
        <header className="pt-safe flex shrink-0 items-center gap-2 border-b border-border bg-surface pl-4 pr-1">
          <Terminal className="h-4 w-4 shrink-0 text-muted" aria-hidden />
          <div className="min-w-0 flex-1 py-2">
            <h2 className="truncate font-mono text-[13px] font-semibold" title={process.command}>
              {command}
            </h2>
            <p className="flex min-w-0 items-center gap-1.5 text-xs text-muted" data-status={process.status}>
              <ProcessGlyph process={process} />
              <span className={clsx(tone === 'failed' && 'text-danger')}>{processStatusText(process)}</span>
              {elapsed !== null && <span className="tabular-nums">· {formatDuration(elapsed)}</span>}
              {process.engine !== 'native' && (
                <span className="flex items-center gap-1">
                  · <ProcessEngineIcon process={process} className="h-3 w-3" /> {engineLabel(process)}
                </span>
              )}
              {process.pid !== null && <span className="tabular-nums">· pid {process.pid}</span>}
              {process.cwd && (
                <span className="hidden min-w-0 truncate sm:inline" title={process.cwd}>
                  · {process.cwd}
                </span>
              )}
            </p>
          </div>
          <IconButton label="Close" onClick={props.onClose}>
            <X className="h-5 w-5" />
          </IconButton>
        </header>

        <div className="flex shrink-0 items-center gap-1 border-b border-border/70 px-3 py-1.5">
          <button type="button" onClick={props.onCopy} disabled={!text} className={clsx(smallButton, 'text-muted hover:bg-raised hover:text-fg')}>
            {copied ? <Check className="h-3.5 w-3.5 text-success" /> : <Copy className="h-3.5 w-3.5" />}
            {copied ? 'Copied' : 'Copy'}
          </button>
          {log.loading && text !== null && <Spinner className="h-3 w-3 text-faint" />}
          <span className="flex-1" />
          {canKill(process) && (
            <KillControls phase={kill.phase} onRequest={props.onKillRequest} onConfirm={props.onKillConfirm} onCancel={props.onKillCancel} />
          )}
        </div>
        {kill.error && (
          <div role="alert" className="border-b border-danger/30 bg-danger/5 px-4 py-1.5 text-xs text-danger">
            Kill failed: {kill.error}
          </div>
        )}
        {log.truncated && (
          <p className="border-b border-border/70 px-4 py-1 text-[11px] text-faint">Showing the last 64 KB of output.</p>
        )}

        {text === null ? (
          <div className="flex flex-1 items-center justify-center text-sm text-muted">
            {log.error ? (
              <span className="flex items-center gap-2 text-danger">
                Couldn’t load the log: {log.error}
                <button type="button" onClick={props.onRetry} className="rounded px-1 text-xs text-muted underline hover:text-fg">
                  Retry
                </button>
              </span>
            ) : (
              <Spinner className="h-5 w-5" />
            )}
          </div>
        ) : (
          <pre
            ref={props.logRef}
            onScroll={props.onScroll}
            tabIndex={0}
            aria-label="Process output"
            className="scroll-thin min-h-0 flex-1 overflow-auto whitespace-pre-wrap break-words px-4 py-3 font-mono text-xs leading-relaxed text-fg"
          >
            {text || <span className="text-faint">(no output yet)</span>}
          </pre>
        )}
        <p className="pb-safe shrink-0 truncate border-t border-border px-4 py-2 font-mono text-[11px] text-faint" title={process.log_path}>
          {process.id} · {process.log_path}
        </p>
      </div>
    </div>
  );
}
