// Project-scoped interactive PTY terminal REST & WebSocket helpers.

import type { ApiClient } from './http';
import type { Transport, VirtualSocket } from './transport';
import type { Timestamp } from './types';

export type TerminalStatus =
  | 'running'
  | 'exited'
  | { state: 'running' }
  | { state: 'exited'; code?: number | null }
  | { status: 'running' }
  | { status: 'exited'; code?: number | null }
  | { exited: { code: number | null } }
  | string;

export interface TerminalRecord {
  id: string;
  project_id: string;
  title: string;
  cwd: string;
  cols: number;
  rows: number;
  status: TerminalStatus;
  save_history: boolean;
  created_at: Timestamp;
}

export interface CreateTerminalRequest {
  title?: string;
  cwd?: string;
  cols?: number;
  rows?: number;
  save_history?: boolean;
}

export interface UpdateTerminalRequest {
  title?: string;
  save_history?: boolean;
  cols?: number;
  rows?: number;
}

export function isTerminalExited(status: TerminalStatus): boolean {
  if (typeof status === 'string') return status !== 'running';
  if ('exited' in status) return true;
  if ('state' in status) return status.state === 'exited';
  if ('status' in status) return status.status === 'exited';
  return false;
}

export function terminalExitCode(status: TerminalStatus): number | null {
  if (typeof status === 'string') return null;
  if ('exited' in status) return status.exited.code ?? null;
  if ('code' in status) return status.code ?? null;
  return null;
}

export function listTerminals(api: ApiClient, projectId: string): Promise<TerminalRecord[]> {
  return api.listTerminals(projectId);
}

export function createTerminal(
  api: ApiClient,
  projectId: string,
  opts?: CreateTerminalRequest,
): Promise<TerminalRecord> {
  return api.createTerminal(projectId, opts);
}

export function renameTerminal(
  api: ApiClient,
  id: string,
  patch: UpdateTerminalRequest,
): Promise<TerminalRecord> {
  return api.updateTerminal(id, patch);
}

export function deleteTerminal(api: ApiClient, id: string): Promise<void> {
  return api.deleteTerminal(id);
}

export function openTerminalSocket(transport: Transport, terminalId: string): VirtualSocket {
  return transport.openSocket(`/api/terminals/${encodeURIComponent(terminalId)}/ws`, ['mahcode.v1']);
}
