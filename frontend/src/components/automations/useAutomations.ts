// Automations for the connected daemon: list state, mutations, and refresh
// on socket events (`automation_updated` / `automation_run`), focus, and
// reconnect. Works against daemons without the feature (status "unsupported").

import { useCallback, useEffect, useMemo, useReducer, useRef } from 'react';
import type { Automation, AutomationInput, AutomationRun } from '../../api/automationTypes';
import type { ApiClient } from '../../api/http';
import type { MahcodeSocket } from '../../api/ws';
import { automationErrorMessage } from '../../lib/automations/errors';
import { automationEventOf, automationNames, automationsReducer, INITIAL_AUTOMATIONS, type AutomationsState } from '../../lib/automations/listState';
import { toast } from '../ui/Toast';

const FOCUS_REFRESH_MIN_MS = 5_000;

export interface AutomationsModel {
  state: AutomationsState;
  names: Map<string, string>;
  refresh: () => void;
  save: (input: AutomationInput, id?: string) => Promise<Automation>;
  setEnabled: (automation: Automation, enabled: boolean) => Promise<void>;
  runNow: (automation: Automation) => Promise<AutomationRun | null>;
  remove: (automation: Automation) => Promise<boolean>;
}

export function useAutomations(api: ApiClient, socket: MahcodeSocket): AutomationsModel {
  const [state, dispatch] = useReducer(automationsReducer, INITIAL_AUTOMATIONS);
  const lastLoad = useRef(0);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const refresh = useCallback(() => {
    lastLoad.current = Date.now();
    api
      .listAutomations()
      .then((automations) => dispatch({ type: 'loaded', automations }))
      .catch((error: unknown) => dispatch({ type: 'failed', error }));
  }, [api]);

  useEffect(() => {
    refresh();
    const onFocus = () => {
      if (document.visibilityState === 'visible' && Date.now() - lastLoad.current > FOCUS_REFRESH_MIN_MS) refresh();
    };
    window.addEventListener('focus', onFocus);
    document.addEventListener('visibilitychange', onFocus);
    return () => {
      window.removeEventListener('focus', onFocus);
      document.removeEventListener('visibilitychange', onFocus);
    };
  }, [refresh]);

  useEffect(() => {
    const schedule = () => {
      if (timer.current) clearTimeout(timer.current);
      timer.current = setTimeout(refresh, 300);
    };
    const offMessage = socket.onMessage((message) => {
      const event = automationEventOf(message);
      if (!event) return;
      if (event.automation) dispatch({ type: 'upsert', automation: event.automation });
      if (event.run) dispatch({ type: 'run', run: event.run });
      // Next-run times and descriptions are server-computed; refetch for them.
      schedule();
    });
    let first = true;
    const offState = socket.onState((connection) => {
      if (connection === 'open' && !first) schedule();
      first = false;
    });
    return () => {
      offMessage();
      offState();
      if (timer.current) clearTimeout(timer.current);
    };
  }, [socket, refresh]);

  const save = useCallback(
    async (input: AutomationInput, id?: string) => {
      const saved = id ? await api.updateAutomation(id, input) : await api.createAutomation(input);
      dispatch({ type: 'upsert', automation: saved });
      return saved;
    },
    [api],
  );

  const setEnabled = useCallback(
    async (automation: Automation, enabled: boolean) => {
      dispatch({ type: 'upsert', automation: { ...automation, enabled } });
      try {
        dispatch({ type: 'upsert', automation: await api.updateAutomation(automation.id, { enabled }) });
      } catch (error) {
        dispatch({ type: 'upsert', automation });
        toast(`Could not ${enabled ? 'enable' : 'pause'} automation: ${automationErrorMessage(error)}`, 'error');
      }
    },
    [api],
  );

  const runNow = useCallback(
    async (automation: Automation) => {
      try {
        const run = await api.runAutomation(automation.id);
        dispatch({ type: 'run', run });
        toast(run.status === 'skipped' ? `Skipped: ${run.error ?? 'previous run still running'}` : `Started “${automation.name}”`);
        return run;
      } catch (error) {
        toast(`Could not run automation: ${automationErrorMessage(error)}`, 'error');
        return null;
      }
    },
    [api],
  );

  const remove = useCallback(
    async (automation: Automation) => {
      try {
        await api.deleteAutomation(automation.id);
        dispatch({ type: 'remove', id: automation.id });
        toast(`Deleted “${automation.name}”`);
        return true;
      } catch (error) {
        toast(`Could not delete automation: ${automationErrorMessage(error)}`, 'error');
        return false;
      }
    },
    [api],
  );

  const names = useMemo(() => automationNames(state.automations), [state.automations]);
  return { state, names, refresh, save, setEnabled, runNow, remove };
}
