import { WifiOff } from 'lucide-react';
import { useEffect, useState } from 'react';
import type { ConnectionState } from '../../api/ws';

/** A reconnect shorter than this goes unmentioned. */
export const BANNER_DELAY_MS = 1_000;

/** "Reconnecting" strip with a manual retry, shown once the socket stays down. */
export function ReconnectBanner({ connection, onRetry }: { connection: ConnectionState; onRetry: () => void }) {
  const down = connection !== 'open';
  const [late, setLate] = useState(false);
  useEffect(() => {
    if (!down) return;
    const timer = setTimeout(() => setLate(true), BANNER_DELAY_MS);
    return () => {
      clearTimeout(timer);
      setLate(false);
    };
  }, [down]);
  if (!down || !late) return null;
  return (
    <div className="flex items-center justify-center gap-2 border-b border-warn/30 bg-warn/10 px-3 py-1.5 text-xs text-fg">
      <WifiOff className="h-3.5 w-3.5 text-warn" />
      {connection === 'connecting' ? 'Connecting to live updates…' : 'Disconnected, reconnecting…'}
      <button type="button" className="underline" onClick={onRetry}>
        Retry now
      </button>
    </div>
  );
}
