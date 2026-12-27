import { createContext, useCallback, useEffect, useMemo, useState } from 'react';
import {
  checkEngineStatus,
  connectEngine,
  getEngineConnectStatus,
  getEngineStatus,
  submitEngineCode,
  type EngineConnectView,
  type EngineState,
  type EngineStatusView,
} from '../api/engines';
import type { CliEngineId } from '../api/onboarding';
import type { ApiClient } from '../api/http';

/** Engine sign-in statuses as consumed by the model picker. */
export interface EngineStatuses {
  engines: readonly EngineState[];
  /** Re-reads the last known statuses (called when the picker opens). */
  refresh: () => void;
  /** "Check again": checks now; rejects when the daemon could not be asked. */
  check: () => Promise<readonly EngineState[]>;
  /** Starts one-click install + sign-in for a CLI engine. */
  connect?: (engine: CliEngineId) => Promise<EngineConnectView>;
  /** Reads current progress of a one-click connect job. */
  connectStatus?: (engine: CliEngineId) => Promise<EngineConnectView>;
  /** Sends a pasted sign-in code to a running job. */
  connectCode?: (engine: CliEngineId, code: string) => Promise<EngineConnectView>;
}

/** Provided per server; without it pickers show every listed model. */
export const EngineStatusContext = createContext<EngineStatuses | null>(null);

/** Window event: the daemon may list other models now. */
export const MODELS_CHANGED_EVENT = 'mahcode:models-changed';

const POLL_MS = 1500;
const POLL_TIMES = 30;

const unusable = (engines: readonly EngineState[]) =>
  engines
    .filter((e) => e.status === 'signed_out' || e.status === 'not_found')
    .map((e) => `${e.id}:${e.status}`)
    .join();

/**
 * Framework-free logic: follows a running check until it ends, and reports
 * when the set of unusable engines changes so the model list is read again.
 */
export function createEngineStatusController({
  get,
  check,
  set,
  onModelsChanged,
}: {
  get: () => Promise<EngineStatusView>;
  check: () => Promise<EngineStatusView>;
  set: (engines: EngineState[]) => void;
  onModelsChanged: () => void;
}) {
  let seq = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let known: string | null = null;

  const apply = (view: EngineStatusView) => {
    const next = unusable(view.engines);
    const changed = known !== null && known !== next;
    known = next;
    set(view.engines);
    return changed;
  };

  const read = (ticket: number, left: number) => {
    get().then(
      (view) => {
        if (ticket !== seq) return;
        if (apply(view)) onModelsChanged();
        if (view.checking && left > 0) timer = setTimeout(() => read(ticket, left - 1), POLL_MS);
      },
      () => {
        /* older daemon or offline: keep what is known */
      },
    );
  };

  return {
    refresh() {
      clearTimeout(timer);
      read(++seq, POLL_TIMES);
    },
    async check(): Promise<readonly EngineState[]> {
      clearTimeout(timer);
      const ticket = ++seq;
      const view = await check();
      if (ticket === seq) {
        apply(view);
        onModelsChanged();
      }
      return view.engines;
    },
    dispose() {
      clearTimeout(timer);
      seq += 1;
    },
  };
}

export function useEngineStatus(api: ApiClient): EngineStatuses {
  const [state, setState] = useState<{ api: ApiClient; engines: readonly EngineState[] }>({ api, engines: [] });

  const controller = useMemo(
    () =>
      createEngineStatusController({
        get: async () => getEngineStatus(api.workspaceClient()),
        check: async () => checkEngineStatus(api.workspaceClient()),
        set: (engines) => setState({ api, engines }),
        onModelsChanged: () => window.dispatchEvent(new Event(MODELS_CHANGED_EVENT)),
      }),
    [api],
  );

  useEffect(() => {
    controller.refresh();
    return () => controller.dispose();
  }, [controller]);

  const connect = useCallback((engine: CliEngineId) => connectEngine(api.workspaceClient(), engine), [api]);
  const connectStatus = useCallback((engine: CliEngineId) => getEngineConnectStatus(api.workspaceClient(), engine), [api]);

  const connectCode = useCallback(
    (engine: CliEngineId, code: string) => submitEngineCode(api.workspaceClient(), engine, code),
    [api],
  );

  // Another server's statuses never apply to this one.
  const engines = state.api === api ? state.engines : [];
  return useMemo(
    () => ({ engines, refresh: controller.refresh, check: controller.check, connect, connectStatus, connectCode }),
    [engines, controller, connect, connectStatus, connectCode],
  );
}
