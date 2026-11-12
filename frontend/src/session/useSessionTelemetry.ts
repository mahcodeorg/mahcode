// Live watchdog status and project compaction settings for one session.
// The daemon sends both right after `subscribe` and re-sends them on change.

import { useEffect, useState } from 'react';
import type { MahcodeSocket } from '../api/ws';
import { applyTelemetryMessage, EMPTY_LIVE_TELEMETRY, type LiveTelemetry } from './telemetry';

export function useSessionTelemetry(socket: MahcodeSocket, sessionId: string): LiveTelemetry {
  const [live, setLive] = useState<LiveTelemetry>(EMPTY_LIVE_TELEMETRY);
  useEffect(() => {
    setLive(EMPTY_LIVE_TELEMETRY);
    return socket.onMessage((message) => setLive((prev) => applyTelemetryMessage(prev, message, sessionId)));
  }, [socket, sessionId]);
  return live;
}
