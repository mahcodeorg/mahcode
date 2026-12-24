import type { WorkspaceHttpClient } from './workspacesHttp';

/** A bot's agent mailbox (`/api/bots/{id}/mailbox`). */
export interface Mailbox {
  enabled: boolean;
  file: string;
  /** `remote/branch`. */
  branch: string;
  instructions: string;
  last_checked_at: number | null;
  last_error: string | null;
  last_change: { author: string; at: number } | null;
  /** New entries wait for the bot to be free. */
  waiting: boolean;
  /** The remote is being looked at now. Absent on older daemons. */
  checking?: boolean;
}

export interface MailboxInfo {
  mailbox: Mailbox | null;
  /** Commits with this author email count as ours. */
  email: string | null;
  suggested_file: string | null;
}

export interface MailboxInput {
  enabled?: boolean;
  file?: string;
  branch?: string;
  instructions?: string;
  take_over?: boolean;
}

/** Saving and checking fetch from the remote, which can be slow. */
const FETCH_TIMEOUT_MS = 100_000;

const path = (botId: string): string => `/api/bots/${encodeURIComponent(botId)}/mailbox`;

export function getMailbox(client: WorkspaceHttpClient, botId: string): Promise<MailboxInfo> {
  return client.request<MailboxInfo>('GET', path(botId));
}

export function saveMailbox(
  client: WorkspaceHttpClient,
  botId: string,
  input: MailboxInput,
): Promise<MailboxInfo> {
  return client.request<MailboxInfo>('PUT', path(botId), input, FETCH_TIMEOUT_MS);
}

export function checkMailbox(
  client: WorkspaceHttpClient,
  botId: string,
): Promise<{ summary: string; info: MailboxInfo }> {
  return client.request('POST', `${path(botId)}/check`, undefined, FETCH_TIMEOUT_MS);
}
