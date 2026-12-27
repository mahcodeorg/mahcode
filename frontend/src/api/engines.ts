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

export type ConnectPhase = 'idle' | 'installing' | 'signing_in' | 'connected' | 'failed';

/** What the person needs to finish a sign-in the daemon cannot finish alone. */
export interface ConnectSignIn {
  /** An https link to the provider's own sign-in page. */
  url: string;
  /** One-time code to type on that page. */
  user_code?: string;
  /** The page shows a code the CLI waits for. */
  accepts_code: boolean;
  /** The link only works in a browser on the daemon's computer. */
  this_computer_only: boolean;
}

export interface EngineConnectView {
  engine: CliEngineId;
  phase: ConnectPhase;
  message?: string;
  sign_in?: ConnectSignIn;
}

/** The last known statuses; answers at once. */
export const getEngineStatus = (c: WorkspaceHttpClient) => c.request<EngineStatusView>('GET', '/api/models/engines');

/** Checks now, then answers. */
export const checkEngineStatus = (c: WorkspaceHttpClient) =>
  c.request<EngineStatusView>('POST', '/api/models/engines/check', undefined, 90_000);

/** Starts one-click install (if missing) + interactive sign-in for an engine. */
export const connectEngine = (c: WorkspaceHttpClient, engine: CliEngineId) =>
  c.request<EngineConnectView>('POST', `/api/models/engines/${engine}/connect`, undefined, 30_000);

/** Reads the current one-click connect job progress for an engine. */
export const getEngineConnectStatus = (c: WorkspaceHttpClient, engine: CliEngineId) =>
  c.request<EngineConnectView>('GET', `/api/models/engines/${engine}/connect`, undefined, 15_000);

/** Passes the code from the sign-in page to the waiting CLI. */
export const submitEngineCode = (c: WorkspaceHttpClient, engine: CliEngineId, code: string) =>
  c.request<EngineConnectView>('POST', `/api/models/engines/${engine}/connect/code`, { code }, 15_000);
