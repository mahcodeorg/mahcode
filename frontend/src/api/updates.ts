// `/api/updates`: whether a newer release exists, and the daily check's setting.

import type { WorkspaceHttpClient } from './workspacesHttp';

export interface UpdateStatus {
  enabled: boolean;
  current: string;
  /** Newer version, or null when up to date (or the check is off). */
  available: string | null;
  /** Command that updates this installation, run on the host. */
  command: string;
}

export function getUpdateStatus(client: WorkspaceHttpClient): Promise<UpdateStatus> {
  return client.request<UpdateStatus>('GET', '/api/updates');
}

export function setUpdateCheck(client: WorkspaceHttpClient, enabled: boolean): Promise<UpdateStatus> {
  return client.request<UpdateStatus>('PUT', '/api/updates', { enabled });
}
