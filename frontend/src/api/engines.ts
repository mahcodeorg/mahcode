// Sign-in status of the CLI engines for the model picker (`routes_engine_status.rs`).

import type { CliEngineId, EngineStatus } from './onboarding';
import type { WorkspaceHttpClient } from './workspacesHttp';

export interface EngineState {
  id: CliEngineId;
  status: EngineStatus;
  login_command?: string;
}

export interface EngineStatusView {
  engines: EngineState[];
  /** The daemon is checking; read again shortly. */
  checking: boolean;
}

/** The last known statuses; answers at once. */
export const getEngineStatus = (c: WorkspaceHttpClient) => c.request<EngineStatusView>('GET', '/api/models/engines');

/** Checks now, then answers. */
export const checkEngineStatus = (c: WorkspaceHttpClient) =>
  c.request<EngineStatusView>('POST', '/api/models/engines/check', undefined, 90_000);
