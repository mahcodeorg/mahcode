import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { ApiError, type ApiClient } from '../../../api/http';
import type { BackgroundProcess } from '../../../api/types';
import { copyText } from '../../../lib/clipboard';
import { cleanLog } from '../../../session/processModel';
import { useNow } from '../tools/SubagentRow';
import { isCloseKey } from '../tools/subagent';
import { ProcessLogPanel, type KillPhase, type LogView } from './ProcessLogPanel';

/** Bytes of log fetched per refresh. */
export const LOG_TAIL_BYTES = 65_536;
/** At most one log refetch per this interval while output streams in. */
export const LOG_REFRESH_MS = 1_000;

function errorText(error: unknown): string {
  if (error instanceof ApiError) return error.code ?? error.detail ?? error.message;
  return error instanceof Error ? error.message : String(error);
}

/**
 * Live log drawer for one background process. Fetches the last 64 KB, then
 * refetches (throttled to once a second) whenever a `process_output` tail
 * arrives or the status changes; stays pinned to the bottom unless the user
 * scrolled up. Esc closes and focus returns to the opener.
 */
export function ProcessLogViewer({
  api,
  process,
  tail,
  onClose,
  onUpdate,
}: {
  api: ApiClient;
  process: BackgroundProcess;
  /** Latest live tail; each change triggers a (throttled) refetch. */
  tail: string | undefined;
  onClose: () => void;
  /** Receives the record returned by a successful kill. */
  onUpdate: (process: BackgroundProcess) => void;
}) {
  const [log, setLog] = useState<LogView>({ text: null, truncated: false, loading: true, error: null });
  const [killPhase, setKillPhase] = useState<KillPhase>('idle');
  const [killError, setKillError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const running = process.status === 'running';
  const now = useNow(running);
  const panelRef = useRef<HTMLDivElement>(null);
  const logRef = useRef<HTMLPreElement>(null);
  const stick = useRef(true);
  const token = useRef(0);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const lastKey = useRef<string | null>(null);

  const fetchLog = useCallback(() => {
    const id = ++token.current;
    setLog((prev) => ({ ...prev, loading: true }));
    api
      .getProcessLog(process.id, LOG_TAIL_BYTES)
      .then((res) => {
        if (id === token.current) setLog({ text: res?.text ?? '', truncated: Boolean(res?.truncated), loading: false, error: null });
      })
      .catch((e: unknown) => {
        if (id === token.current) setLog((prev) => ({ ...prev, loading: false, error: errorText(e) }));
      });
  }, [api, process.id]);

  // Initial load, then a throttled refetch on every new tail or status change.
  const changeKey = `${process.status}|${tail ?? ''}`;
  useEffect(() => {
    if (lastKey.current === null) {
      lastKey.current = changeKey;
      fetchLog();
      return;
    }
    if (lastKey.current === changeKey || timer.current) return;
    lastKey.current = changeKey;
    timer.current = setTimeout(() => {
      timer.current = null;
      fetchLog();
    }, LOG_REFRESH_MS);
  }, [changeKey, fetchLog]);
  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
      timer.current = null;
      token.current++;
      lastKey.current = null; // a StrictMode remount loads again
    },
    [],
  );

  // Focus the drawer, close on Esc, and give focus back to the opener.
  useEffect(() => {
    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    panelRef.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (!isCloseKey(event)) return;
      event.preventDefault();
      onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('keydown', onKey);
      opener?.focus?.();
    };
  }, [onClose]);

  useLayoutEffect(() => {
    const el = logRef.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [log.text]);

  const onScroll = () => {
    const el = logRef.current;
    if (el) stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 48;
  };

  const onCopy = () => {
    if (!log.text) return;
    void copyText(cleanLog(log.text)).then((ok) => {
      if (!ok) return;
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    });
  };

  const onKillConfirm = () => {
    setKillPhase('killing');
    setKillError(null);
    api
      .killProcess(process.id)
      .then((record) => {
        if (record) onUpdate(record);
        setKillPhase('idle');
      })
      .catch((e: unknown) => {
        setKillError(errorText(e));
        setKillPhase('idle');
      });
  };

  return createPortal(
    <ProcessLogPanel
      process={process}
      now={now}
      log={log}
      kill={{ phase: killPhase, error: killError }}
      copied={copied}
      panelRef={panelRef}
      logRef={logRef}
      onScroll={onScroll}
      onClose={onClose}
      onCopy={onCopy}
      onRetry={fetchLog}
      onKillRequest={() => {
        setKillError(null);
        setKillPhase('confirm');
      }}
      onKillConfirm={onKillConfirm}
      onKillCancel={() => setKillPhase('idle')}
    />,
    document.body,
  );
}
