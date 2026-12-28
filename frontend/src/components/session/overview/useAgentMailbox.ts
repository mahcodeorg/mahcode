import { useCallback, useEffect, useRef, useState } from 'react';
import { ApiError } from '../../../api/errors';
import type { ApiClient } from '../../../api/http';
import { saveMailbox, type MailboxInfo, type MailboxInput } from '../../../api/mailbox';
import type { MahcodeSocket } from '../../../api/ws';
import { useMailboxInfo } from './useMailboxInfo';

interface Fields {
  enabled: boolean;
  file: string;
  branch: string;
  instructions: string;
}

function fieldsOf(info: MailboxInfo): Fields {
  const mailbox = info.mailbox;
  return {
    enabled: mailbox?.enabled ?? false,
    file: mailbox?.file ?? info.suggested_file ?? '',
    branch: mailbox?.branch ?? '',
    instructions: mailbox?.instructions ?? '',
  };
}

/**
 * State of the Agent mailbox settings. It is its own record, saved with the
 * modal's Save button through `save`.
 */
export function useAgentMailbox(api: ApiClient | undefined, botId: string | undefined, socket?: MahcodeSocket) {
  const data = useMailboxInfo(api, socket, botId);
  const { info, client, apply, clearCheckResult } = data;
  /** What the user changed and has not saved; the rest follows the daemon. */
  const [edits, setEdits] = useState<Partial<Fields>>({});
  const [error, setError] = useState<string | null>(null);
  const [takenBy, setTakenBy] = useState<string | null>(null);
  const [takeOver, setTakeOver] = useState(false);
  const [saving, setSaving] = useState(false);
  const seqRef = useRef(0);

  useEffect(() => {
    seqRef.current += 1;
    setEdits({});
    setError(null);
    setTakenBy(null);
    setTakeOver(false);
    setSaving(false);
    return () => {
      seqRef.current += 1;
    };
  }, [botId]);

  const saved = info ? fieldsOf(info) : null;
  const fields: Fields = { ...(saved ?? { enabled: false, file: '', branch: '', instructions: '' }), ...edits };

  const change = useCallback(
    (patch: Partial<Fields>) => {
      setEdits((current) => ({ ...current, ...patch }));
      setError(null);
      clearCheckResult();
      // A different file has a different owner.
      if (patch.file !== undefined) {
        setTakenBy(null);
        setTakeOver(false);
      }
    },
    [clearCheckResult],
  );

  const exists = Boolean(info?.mailbox);
  // Without a mailbox only switching it on is a change.
  const dirty = Boolean(
    saved &&
      (exists
        ? fields.enabled !== saved.enabled ||
          fields.file.trim() !== saved.file ||
          fields.branch.trim() !== saved.branch ||
          fields.instructions.trim() !== saved.instructions ||
          takeOver
        : fields.enabled),
  );

  /** `false` keeps the modal open: the save failed or left an error to read. */
  const save = async (): Promise<boolean> => {
    if (!client || !botId || !saved) return true;
    const seq = seqRef.current;
    const input: MailboxInput = {
      enabled: fields.enabled,
      file: fields.file.trim(),
      instructions: fields.instructions.trim(),
      ...(fields.branch.trim() !== saved.branch ? { branch: fields.branch.trim() } : {}),
      ...(takeOver ? { take_over: true } : {}),
    };
    setSaving(true);
    setError(null);
    try {
      const next = await saveMailbox(client, botId, input);
      if (seq !== seqRef.current) return false;
      apply(next);
      setEdits({});
      setTakenBy(null);
      setTakeOver(false);
      return !next.mailbox?.last_error;
    } catch (err) {
      if (seq !== seqRef.current) return false;
      const message = (err instanceof ApiError && err.detail) || (err as Error).message;
      if (err instanceof ApiError && err.code === 'mailbox_in_use') setTakenBy(message);
      else setError(message || 'Could not save the mailbox');
      return false;
    } finally {
      if (seq === seqRef.current) setSaving(false);
    }
  };

  const result = data.checkResult;
  return {
    available: Boolean(api && botId) && data.supported,
    info,
    fields,
    change,
    dirty,
    save,
    saving,
    checkNow: data.checkNow,
    checking: data.checking,
    // A failure's text is already shown in the status.
    checkResult: result && !result.requestFailed ? (result.failed ? 'Check failed.' : result.text) : null,
    loadError: data.loadError,
    error: error ?? (result?.requestFailed ? result.text : null),
    takenBy,
    takeOver,
    moveHere: () => setTakeOver(true),
  };
}

export type AgentMailboxState = ReturnType<typeof useAgentMailbox>;
