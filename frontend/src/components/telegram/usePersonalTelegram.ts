import { useCallback, useEffect, useRef, useState } from 'react';
import { ApiError } from '../../api/errors';
import type { ApiClient } from '../../api/http';
import { personalTelegramApi, type PersonalTelegramStatus } from '../../api/telegramPersonal';

type Client = ReturnType<typeof personalTelegramApi>;

const problemText = (problem: unknown) =>
  (problem instanceof ApiError && problem.detail) || (problem as Error).message;

/** Quickly while something is about to change, such as a pairing. */
export function personalPollInterval(status: PersonalTelegramStatus | null): number {
  const waiting = !status || status.state === 'connecting' || status.bots.some((bot) => bot.invite);
  return waiting ? 2_000 : 10_000;
}

/** The personal Telegram status, re-read so a new pairing shows by itself. */
export function usePersonalTelegram(api: ApiClient | undefined) {
  const [status, setStatus] = useState<PersonalTelegramStatus | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // Bumped by actions so a status read started earlier cannot overwrite them.
  const version = useRef(0);

  const refresh = useCallback(async () => {
    if (!api) return;
    const started = version.current;
    try {
      const next = await personalTelegramApi(api).status();
      // Only the personal routes answer with a list of bots.
      if (started === version.current && Array.isArray(next.bots)) setStatus(next);
    } catch (problem) {
      if (started === version.current) setFailure(problemText(problem));
    }
  }, [api]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const interval = personalPollInterval(status);
  useEffect(() => {
    const timer = setInterval(() => void refresh(), interval);
    return () => clearInterval(timer);
  }, [refresh, interval]);

  /** Run one change; true when it worked. */
  const act = useCallback(
    async (change: (client: Client) => Promise<PersonalTelegramStatus>) => {
      if (!api) return false;
      version.current += 1;
      setBusy(true);
      setFailure(null);
      try {
        const next = await change(personalTelegramApi(api));
        version.current += 1;
        if (Array.isArray(next.bots)) setStatus(next);
        return true;
      } catch (problem) {
        version.current += 1;
        setFailure(problemText(problem));
        void refresh();
        return false;
      } finally {
        setBusy(false);
      }
    },
    [api, refresh],
  );

  return { status, failure, busy, act };
}

export type PersonalTelegram = ReturnType<typeof usePersonalTelegram>;
