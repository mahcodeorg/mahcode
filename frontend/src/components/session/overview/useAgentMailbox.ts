import { useCallback, useEffect, useMemo, useState } from 'react';
import { ApiError } from '../../../api/errors';
import type { ApiClient } from '../../../api/http';
import { checkMailbox, getMailbox, saveMailbox, type MailboxInfo, type MailboxInput } from '../../../api/mailbox';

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
export function useAgentMailbox(api: ApiClient | undefined, botId: string | undefined) {
  const [info, setInfo] = useState<MailboxInfo | null>(null);
  const [fields, setFields] = useState<Fields>({ enabled: false, file: '', branch: '', instructions: '' });
  /** False on daemons that predate the mailbox: the section is hidden. */
  const [supported, setSupported] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [takenBy, setTakenBy] = useState<string | null>(null);
  const [takeOver, setTakeOver] = useState(false);
  const [saving, setSaving] = useState(false);
  const [checking, setChecking] = useState(false);
  const [checkResult, setCheckResult] = useState<string | null>(null);

  const client = useMemo(() => api?.workspaceClient?.(), [api]);

  useEffect(() => {
    if (!client || !botId) return;
    let live = true;
    getMailbox(client, botId)
      .then((next) => {
        if (!live || !next || !('mailbox' in next)) return;
        setInfo(next);
        setFields(fieldsOf(next));
      })
      .catch((err: unknown) => {
        if (!live) return;
        if (err instanceof ApiError && err.status === 404) setSupported(false);
        else setLoadError((err as Error).message || 'Could not load the mailbox');
      });
    return () => {
      live = false;
    };
  }, [client, botId]);

  const change = useCallback((patch: Partial<Fields>) => {
    setFields((current) => ({ ...current, ...patch }));
    setError(null);
    setCheckResult(null);
    // A different file has a different owner.
    if (patch.file !== undefined) {
      setTakenBy(null);
      setTakeOver(false);
    }
  }, []);

  const saved = info ? fieldsOf(info) : null;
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
      setInfo(next);
      setFields(fieldsOf(next));
      setTakenBy(null);
      setTakeOver(false);
      return !next.mailbox?.last_error;
    } catch (err) {
      const message = (err instanceof ApiError && err.detail) || (err as Error).message;
      if (err instanceof ApiError && err.code === 'mailbox_in_use') setTakenBy(message);
      else setError(message || 'Could not save the mailbox');
      return false;
    } finally {
      setSaving(false);
    }
  };

  const checkNow = async () => {
    if (!client || !botId || checking) return;
    setChecking(true);
    setCheckResult(null);
    setError(null);
    try {
      const result = await checkMailbox(client, botId);
      // Only the status: edits not yet saved stay.
      setInfo(result.info);
      // A failure's text is already shown in the status.
      setCheckResult(result.info.mailbox?.last_error ? 'Check failed.' : result.summary);
    } catch (err) {
      setError((err as Error).message || 'Could not check the mailbox');
    } finally {
      setChecking(false);
    }
  };

  return {
    available: Boolean(api && botId) && supported,
    info,
    fields,
    change,
    dirty,
    save,
    saving,
    checkNow,
    checking,
    checkResult,
    loadError,
    error,
    takenBy,
    takeOver,
    moveHere: () => setTakeOver(true),
  };
}

export type AgentMailboxState = ReturnType<typeof useAgentMailbox>;
