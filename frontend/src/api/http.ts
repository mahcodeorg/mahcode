// REST client for one mahcode daemon.

import type { ServerConfig } from '../store/servers';
import { TOKEN_TRANSPORT_MESSAGE, canSendToken } from '../store/tokenPolicy';
import {
  TOKEN_REJECTED_MESSAGE,
  authKey,
  getAuthState,
  markThrottled,
  markTokenRejected,
  parseRetryAfter,
  throttledMessage,
} from '../store/authState';
import type {
  CancelResponse,
  CreateProjectRequest,
  CreateSessionRequest,
  HealthResponse,
  MessageRecord,
  ModelInfo,
  ProjectRecord,
  SessionRecord,
  UpdateSessionRequest,
} from './types';

export class ApiError extends Error {
  constructor(
    message: string,
    readonly status: number,
  ) {
    super(message);
    this.name = 'ApiError';
  }
}

const DEFAULT_TIMEOUT_MS = 15_000;

/** Error thrown locally, without a request, while the server's auth state blocks traffic. */
export function authBlockedError(key: string, now = Date.now()): ApiError | null {
  const state = getAuthState(key, now);
  if (state.kind === 'token_rejected') return new ApiError(TOKEN_REJECTED_MESSAGE, 401);
  if (state.kind === 'throttled') return new ApiError(throttledMessage(state.until, now), 429);
  return null;
}

export class ApiClient {
  private readonly authKey: string;

  constructor(private readonly server: Pick<ServerConfig, 'baseUrl' | 'token'> & { id?: string }) {
    this.authKey = authKey(server);
  }

  private async request<T>(method: string, path: string, body?: unknown, timeoutMs = DEFAULT_TIMEOUT_MS): Promise<T> {
    // A rejected token or an active throttle: every further request would only
    // extend the daemon's per-IP lockout, so fail locally instead.
    const blocked = authBlockedError(this.authKey);
    if (blocked) throw blocked;
    const headers: Record<string, string> = { Accept: 'application/json' };
    if (this.server.token) {
      // Defense in depth: never send the token over cleartext to a remote host.
      if (!canSendToken(this.server.baseUrl)) throw new ApiError(TOKEN_TRANSPORT_MESSAGE, 0);
      headers.Authorization = `Bearer ${this.server.token}`;
    }
    if (body !== undefined) headers['Content-Type'] = 'application/json';
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), timeoutMs);
    let response: Response;
    try {
      response = await fetch(`${this.server.baseUrl}${path}`, {
        method,
        headers,
        body: body === undefined ? undefined : JSON.stringify(body),
        signal: controller.signal,
      });
    } catch (error) {
      const reason = controller.signal.aborted ? 'request timed out' : (error as Error).message || 'network error';
      throw new ApiError(`Cannot reach server (${reason})`, 0);
    } finally {
      clearTimeout(timer);
    }
    if (response.status === 429) {
      const until = parseRetryAfter(response.headers.get('Retry-After'));
      markThrottled(this.authKey, until);
      throw new ApiError(throttledMessage(until), 429);
    }
    if (response.status === 401) {
      markTokenRejected(this.authKey);
      throw new ApiError(TOKEN_REJECTED_MESSAGE, 401);
    }
    if (!response.ok) {
      let detail = response.statusText;
      try {
        const data = (await response.json()) as { error?: string; message?: string };
        detail = data.message ?? data.error ?? detail;
      } catch {
        /* non-JSON error body */
      }
      throw new ApiError(`${response.status} ${detail}`.trim(), response.status);
    }
    if (response.status === 204) return undefined as T;
    const text = await response.text();
    return (text ? JSON.parse(text) : undefined) as T;
  }

  health(): Promise<HealthResponse> {
    return this.request('GET', '/api/health', undefined, 8_000);
  }

  listProjects(): Promise<ProjectRecord[]> {
    return this.request('GET', '/api/projects');
  }

  createProject(body: CreateProjectRequest): Promise<ProjectRecord> {
    return this.request('POST', '/api/projects', body);
  }

  listSessions(): Promise<SessionRecord[]> {
    return this.request('GET', '/api/sessions');
  }

  getSession(id: string): Promise<SessionRecord> {
    return this.request('GET', `/api/sessions/${encodeURIComponent(id)}`);
  }

  createSession(body: CreateSessionRequest): Promise<SessionRecord> {
    return this.request('POST', '/api/sessions', body);
  }

  updateSession(id: string, body: UpdateSessionRequest): Promise<SessionRecord> {
    return this.request('PATCH', `/api/sessions/${encodeURIComponent(id)}`, body);
  }

  deleteSession(id: string): Promise<void> {
    return this.request('DELETE', `/api/sessions/${encodeURIComponent(id)}`);
  }

  listMessages(id: string): Promise<MessageRecord[]> {
    return this.request('GET', `/api/sessions/${encodeURIComponent(id)}/messages`, undefined, 30_000);
  }

  cancelSession(id: string): Promise<CancelResponse> {
    return this.request('POST', `/api/sessions/${encodeURIComponent(id)}/cancel`);
  }

  listModels(): Promise<ModelInfo[]> {
    return this.request('GET', '/api/models');
  }

  /** Re-discover gateway models and persist the catalog cache. */
  refreshModels(): Promise<{ refreshed: boolean; modelCount: number; warning?: string | null }> {
    return this.request('POST', '/api/models/refresh', undefined, 60_000);
  }
}

/** `ws(s)://host/api/ws` derived from the HTTP base URL. */
export function wsUrlFor(baseUrl: string): string {
  const url = new URL(baseUrl);
  url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
  url.pathname = `${url.pathname.replace(/\/+$/, '')}/api/ws`;
  url.search = '';
  url.hash = '';
  return url.toString();
}
