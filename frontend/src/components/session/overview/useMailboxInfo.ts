// A bot's mailbox as the daemon has it, shared by the settings tab and the
// overview row: read from `GET .../mailbox` and re-read when the daemon says it
// changed, or after a reconnect or app resume.

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ApiError } from '../../../api/errors';
import type { ApiClient } from '../../../api/http';
import { checkMailbox, getMailbox, type MailboxInfo } from '../../../api/mailbox';
import type { MahcodeSocket } from '../../../api/ws';

/** The outcome of the last "Check now" from here. */
export interface CheckResult {
  /** The daemon's summary, or why the request failed. */
  text: string;
  failed: boolean;
  /** The check itself could not be requested. */
  requestFailed: boolean;
}

interface State {
  info: MailboxInfo | null;
  /** False on daemons that predate the mailbox. */
  supported: boolean;
  loadError: string | null;
}

export function useMailboxInfo(api: ApiClient | undefined, socket: MahcodeSocket | undefined, botId: string | undefined) {
  const [state, setState] = useState<State>({ info: null, supported: true, loadError: null });
  const [checking, setChecking] = useState(false);
  const [checkResult, setCheckResult] = useState<CheckResult | null>(null);
  const client = useMemo(() => api?.workspaceClient?.(), [api]);
  // Only the newest answer applies: a slower, older one is stale.
  const seqRef = useRef(0);
  // Bumped only when botId changes or on unmount (independent of apply/refresh).
  const botSeqRef = useRef(0);

  const apply = useCallback((info: MailboxInfo) => {
    seqRef.current += 1;
    setState({ info, supported: true, loadError: null });
  }, []);

  const refresh = useCallback(() => {
    if (!client || !botId) return;
    const seq = ++seqRef.current;
    getMailbox(client, botId).then(
      (info) => {
        if (seq !== seqRef.current || !info || !('mailbox' in info)) return;
        setState({ info, supported: true, loadError: null });
      },
      (error: unknown) => {
        if (seq !== seqRef.current) return;
        if (error instanceof ApiError && error.status === 404) {
          setState({ info: null, supported: false, loadError: null });
          return;
        }
        const loadError = (error as Error).message || 'Could not load the mailbox';
        // An older copy is better than none.
        setState((prev) => (prev.info ? prev : { ...prev, loadError }));
      },
    );
  }, [client, botId]);

  useEffect(() => {
    seqRef.current += 1;
    botSeqRef.current += 1;
    setState({ info: null, supported: true, loadError: null });
    setChecking(false);
    setCheckResult(null);
    refresh();
    if (!botId || !socket)
      return () => {
        seqRef.current += 1;
        botSeqRef.current += 1;
      };
    const offMessage = socket.onMessage((message) => {
      if (message.kind === 'event' && message.type === 'mailbox_changed' && message.bot_id === botId) refresh();
    });
    const offState = socket.onState((connection) => {
      if (connection === 'open') refresh();
    });
    const offResume = socket.onResume(refresh);
    return () => {
      seqRef.current += 1;
      botSeqRef.current += 1;
      offMessage();
      offState();
      offResume();
    };
  }, [socket, botId, refresh]);

  const checkNow = useCallback(async () => {
    if (!client || !botId) return;
    const botSeq = botSeqRef.current;
    setChecking(true);
    setCheckResult(null);
    try {
      const result = await checkMailbox(client, botId);
      if (botSeq !== botSeqRef.current) return;
      apply(result.info);
      setCheckResult({ text: result.summary, failed: Boolean(result.info.mailbox?.last_error), requestFailed: false });
    } catch (err) {
      if (botSeq !== botSeqRef.current) return;
      setCheckResult({ text: (err as Error).message || 'Could not check the mailbox', failed: true, requestFailed: true });
    } finally {
      if (botSeq === botSeqRef.current) setChecking(false);
    }
  }, [client, botId, apply]);

  const clearCheckResult = useCallback(() => setCheckResult(null), []);

  return {
    ...state,
    client,
    apply,
    checkNow,
    /** A check is running, started here or anywhere else. */
    checking: checking || Boolean(state.info?.mailbox?.checking),
    checkResult,
    clearCheckResult,
  };
}
