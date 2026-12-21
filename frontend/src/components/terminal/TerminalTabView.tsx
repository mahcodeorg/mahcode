import { useState } from 'react';
import type { Transport } from '../../api/transport';
import { TerminalPane } from './TerminalPane';

/**
 * A project terminal shown as a top-level workspace tab: the shell fills the
 * whole pane, with no inner tab bar or empty state. The tab strip owns
 * creating and closing it.
 */
export function TerminalTabView({
  terminalId,
  transport,
  onClose,
}: {
  terminalId: string;
  transport: Transport;
  /** Closes the tab (used after the shell exits). */
  onClose: () => void;
}) {
  const [exit, setExit] = useState<{ code: number | null } | null>(null);
  return (
    <div className="relative flex min-h-0 flex-1 flex-col bg-[#0b0b0d]">
      <div className="min-h-0 flex-1 px-3 pt-2 pb-1">
        <TerminalPane terminalId={terminalId} transport={transport} visible onExit={(code) => setExit({ code })} />
      </div>
      {exit && (
        <div className="flex shrink-0 items-center justify-between gap-3 border-t border-white/10 px-4 py-2 text-xs text-white/60">
          <span>Shell exited{exit.code !== null ? ` with code ${exit.code}` : ''}.</span>
          <button type="button" onClick={onClose} className="rounded-md px-2 py-1 text-white/80 hover:bg-white/10 hover:text-white">
            Close tab
          </button>
        </div>
      )}
    </div>
  );
}
