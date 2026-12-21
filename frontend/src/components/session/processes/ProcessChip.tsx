import { clsx } from 'clsx';
import { useContext } from 'react';
import { processTone } from '../../../session/processModel';
import { ProcessLinkContext } from './parts';

/**
 * Small "background process · running" chip on the tool card whose call
 * started a process; opens the process log. Renders nothing otherwise.
 */
export function ProcessChip({ callId }: { callId: string }) {
  const links = useContext(ProcessLinkContext);
  const process = links?.byCallId(callId);
  if (!links || !process) return null;
  const tone = processTone(process);
  return (
    <button
      type="button"
      onClick={() => links.open(process.id)}
      title={`Open the log of background process ${process.id}`}
      className={clsx(
        'inline-flex h-5 shrink-0 items-center gap-1 rounded-full border px-1.5 text-[11px] leading-none transition-colors touch:h-7',
        tone === 'running'
          ? 'border-accent/30 bg-accent/10 text-accent hover:bg-accent/15'
          : tone === 'failed'
            ? 'border-danger/30 text-danger/90 hover:bg-danger/10'
            : 'border-border text-faint hover:bg-raised hover:text-muted',
      )}
    >
      {tone === 'running' && <span aria-hidden className="pulse-dot h-1.5 w-1.5 rounded-full bg-working" />}
      background process · {process.status === 'running' ? 'running' : process.status}
    </button>
  );
}
