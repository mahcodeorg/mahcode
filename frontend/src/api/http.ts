// REST client for one mahcode daemon, over a direct or relay `Transport`.

import type { ServerConfig } from '../store/servers';
import {
  TOKEN_REJECTED_MESSAGE,
  authKey,
  markThrottled,
  markTokenRejected,
  parseRetryAfter,
  throttledMessage,
} from '../store/authState';
import { ApiError, authBlockedError } from './errors';
import { DirectTransport, type Transport } from './transport';
import { MODEL_ACTION_TIMEOUT_MS, type HttpMethod, type WorkspaceHttpClient } from './workspacesHttp';
import type {
  Automation,
  AutomationInput,
  AutomationPatch,
  AutomationRun,
  Schedule,
  SchedulePreview,
} from './automationTypes';
import type {
  CreateMemoryInput,
  ListMemoriesQuery,
  MemoryRecord,
  ReflectionRunRecord,
  ReflectionSettings,
  UpdateMemoryInput,
} from './memoryTypes';
import type { QuotaWarmupSettings } from './quotaWarmupTypes';
import {
  usageRoutes,
  type ProviderUsage,
  type UsageHistory,
  type UsageHistoryQuery,
  type UsageOverview,
  type UsageProviderId,
} from './usage';
import type {
  AgentEntry,
  AntigravityQuotaSnapshot,
  AttachmentRecord,
  UploadPieceResponse,
  UploadStartResponse,
  BackgroundProcess,
  CancelResponse,
  CompactionLiveResponse,
  CreateProjectRequest,
  CreateSessionRequest,
  CreateWorktreeResponse,
  HealthResponse,
  McpServerStatus,
  MessageRecord,
  ModelInfo,
  ProcessLogResponse,
  ProjectRecord,
  PatchProjectRequest,
  RelayDevice,
  SessionGitStatus,
  SessionRecord,
  SkillEntry,
  UpdateSessionRequest,
  UploadAttachmentRequest,
} from './types';

export { ApiError, authBlockedError } from './errors';
export { wsUrlFor } from './transport';

const DEFAULT_TIMEOUT_MS = 15_000;

/** How `listSessionMcp` may trigger live MCP discovery. */
export type McpReadMode = 'cached' | 'auto' | 'refresh';

export interface RelayStatus {
  state: 'disabled' | 'connecting' | 'online' | 'offline' | 'credential_rejected';
  relay_url?: string | null;
  machine_name?: string | null;
  last_error?: string | null;
}

export class ApiClient {
  private readonly authKey: string;
  private readonly transport: Transport;
  private readonly rejectedMessage: string;

  constructor(server: Pick<ServerConfig, 'baseUrl' | 'token'> & { id?: string }, transport?: Transport) {
    this.authKey = authKey(server);
    this.transport = transport ?? new DirectTransport(server);
    this.rejectedMessage = this.transport.rejectedMessage ?? TOKEN_REJECTED_MESSAGE;
  }

  /** Sends one request and applies the shared auth/throttle/error handling. */
  private async send(
    method: string,
    path: string,
    body: unknown,
    timeoutMs: number,
    accept = 'application/json',
  ): Promise<Awaited<ReturnType<Transport['request']>>> {
    // A rejected token or an active throttle: every further request would only
    // extend the daemon's per-IP lockout, so fail locally instead.
    const blocked = authBlockedError(this.authKey, Date.now(), this.rejectedMessage);
    if (blocked) throw blocked;
    const headers: Record<string, string> = { Accept: accept };
    if (body !== undefined) headers['Content-Type'] = 'application/json';
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), timeoutMs);
    let response: Awaited<ReturnType<Transport['request']>>;
    try {
      response = await this.transport.request(method, path, {
        headers,
        body: body === undefined ? undefined : JSON.stringify(body),
        signal: controller.signal,
      });
    } catch (error) {
      if (error instanceof ApiError) throw error;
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
      throw new ApiError(this.rejectedMessage, 401);
    }
    if (response.status < 200 || response.status >= 300) {
      const text = await response.text().catch(() => '');
      let detail = '';
      let code: string | undefined;
      let message: string | undefined;
      try {
        const data = JSON.parse(text) as { error?: string; message?: string };
        detail = data.message ?? data.error ?? '';
        code = typeof data.error === 'string' ? data.error : undefined;
        message = typeof data.message === 'string' ? data.message : undefined;
      } catch {
        /* non-JSON error body */
      }
      throw new ApiError(`${response.status} ${detail}`.trim(), response.status, code, message);
    }
    return response;
  }

  /** Adapter for the typed workspace / git-review helpers (`workspacesHttp`, `gitReviewHttp`). */
  workspaceClient(): WorkspaceHttpClient {
    return {
      request: <T,>(method: HttpMethod, path: string, body?: unknown, timeoutMs?: number) =>
        this.request<T>(method, path, body, timeoutMs),
    };
  }

  private async request<T>(method: string, path: string, body?: unknown, timeoutMs = DEFAULT_TIMEOUT_MS): Promise<T> {
    const response = await this.send(method, path, body, timeoutMs);
    if (response.status === 204) return undefined as T;
    const text = await response.text().catch(() => '');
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

  /** Manual order and/or sidebar parent of a project (422 `invalid_parent_project`). */
  patchProject(id: string, body: PatchProjectRequest): Promise<ProjectRecord> {
    return this.request('PATCH', `/api/projects/${encodeURIComponent(id)}`, body);
  }

  /** Delete a project registration and all of its sessions (409 while one is busy). */
  deleteProject(id: string): Promise<{ id: string; deleted_sessions: string[] }> {
    return this.request('DELETE', `/api/projects/${encodeURIComponent(id)}`, undefined, 120_000);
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

  getMigrationPreview(id: string, model: string): Promise<import('./types').MigrationPreviewResponse> {
    return this.request(
      'GET',
      `/api/sessions/${encodeURIComponent(id)}/migration-preview?model=${encodeURIComponent(model)}`,
    );
  }

  getCompactionLive(sessionId: string): Promise<CompactionLiveResponse> {
    return this.request('GET', `/api/sessions/${encodeURIComponent(sessionId)}/compaction/live`);
  }

  deleteSession(id: string): Promise<void> {
    return this.request('DELETE', `/api/sessions/${encodeURIComponent(id)}`);
  }

  forkSession(id: string): Promise<SessionRecord> {
    return this.request('POST', `/api/sessions/${encodeURIComponent(id)}/fork`);
  }

  getSessionGit(id: string): Promise<SessionGitStatus> {
    return this.request('GET', `/api/sessions/${encodeURIComponent(id)}/git`);
  }

  checkoutSessionBranch(id: string, branch: string): Promise<SessionGitStatus> {
    return this.request('POST', `/api/sessions/${encodeURIComponent(id)}/git/checkout`, { branch });
  }

  createSessionWorktree(
    id: string,
    body: { base_branch?: string; branch_name?: string } = {},
  ): Promise<CreateWorktreeResponse> {
    return this.request('POST', `/api/sessions/${encodeURIComponent(id)}/git/worktree`, body);
  }

  listMessages(id: string): Promise<MessageRecord[]> {
    return this.request('GET', `/api/sessions/${encodeURIComponent(id)}/messages`, undefined, 30_000);
  }

  async listMessagesPage(
    id: string,
    limit: number,
    before?: string,
  ): Promise<{ messages: MessageRecord[]; hasMore: boolean }> {
    const query = new URLSearchParams({ limit: String(limit + 1) });
    if (before) query.set('before', before);
    const messages = await this.request<MessageRecord[]>(
      'GET',
      `/api/sessions/${encodeURIComponent(id)}/messages?${query.toString()}`,
      undefined,
      30_000,
    );
    const hasMore = messages.length > limit;
    return {
      messages: hasMore ? messages.slice(messages.length - limit) : messages,
      hasMore,
    };
  }

  /** Uploads one image; append the returned `path` to the message text (TUI wire format). */
  uploadAttachment(sessionId: string, body: UploadAttachmentRequest): Promise<AttachmentRecord> {
    return this.request('POST', `/api/sessions/${encodeURIComponent(sessionId)}/attachments`, body, 120_000);
  }

  startUpload(sessionId: string, body: { name: string; size: number }): Promise<UploadStartResponse> {
    return this.request('POST', `/api/sessions/${encodeURIComponent(sessionId)}/uploads`, body);
  }

  uploadPiece(sessionId: string, uploadId: string, body: { offset: number; data: string }): Promise<UploadPieceResponse> {
    const path = `/api/sessions/${encodeURIComponent(sessionId)}/uploads/${encodeURIComponent(uploadId)}`;
    return this.request('PUT', path, body, 120_000);
  }

  cancelUpload(sessionId: string, uploadId: string): Promise<void> {
    const path = `/api/sessions/${encodeURIComponent(sessionId)}/uploads/${encodeURIComponent(uploadId)}`;
    return this.request('DELETE', path);
  }

  /** Downloads a stored file in pieces, which fit under the relay's response cap. */
  async downloadAttachment(sessionId: string, name: string): Promise<Blob> {
    const piece = 2 * 1024 * 1024;
    const base = `/api/sessions/${encodeURIComponent(sessionId)}/attachments/${encodeURIComponent(name)}`;
    const parts: ArrayBuffer[] = [];
    for (let part = 0; ; part += 1) {
      const response = await this.send('GET', `${base}?part=${part}`, undefined, 60_000, 'application/octet-stream');
      const bytes = await response.arrayBuffer();
      parts.push(bytes);
      if (bytes.byteLength < piece) break;
    }
    return new Blob(parts, { type: 'application/octet-stream' });
  }

  /** Downloads a stored attachment as a Blob (for thumbnails of sent messages). */
  async getAttachment(sessionId: string, name: string): Promise<Blob> {
    const response = await this.send(
      'GET',
      `/api/sessions/${encodeURIComponent(sessionId)}/attachments/${encodeURIComponent(name)}`,
      undefined,
      60_000,
      'image/*',
    );
    const type = response.headers.get('Content-Type') ?? 'application/octet-stream';
    return new Blob([await response.arrayBuffer()], { type });
  }

  /** Downloads an image file the session referenced (agent screenshots etc.) as a Blob. */
  async fetchSessionImage(sessionId: string, path: string): Promise<Blob> {
    const response = await this.send(
      'GET',
      `/api/sessions/${encodeURIComponent(sessionId)}/image?path=${encodeURIComponent(path)}`,
      undefined,
      60_000,
      'image/*',
    );
    const type = response.headers.get('Content-Type') ?? 'application/octet-stream';
    return new Blob([await response.arrayBuffer()], { type });
  }

  /** The model of a catalog 3D character; the daemon downloads it on first use. */
  async getCharacterModel(id: string): Promise<ArrayBuffer> {
    const path = `/api/avatars-3d/${encodeURIComponent(id)}/model`;
    const response = await this.send('GET', path, undefined, 90_000, 'model/gltf-binary');
    return response.arrayBuffer();
  }

  /** A `.vrma` animation clip for 3D characters, cached by the daemon. */
  async getCharacterAnimation(clip: string): Promise<ArrayBuffer> {
    const path = `/api/avatars-3d/vrma/${encodeURIComponent(clip)}`;
    const response = await this.send('GET', path, undefined, 30_000, 'model/gltf-binary');
    return response.arrayBuffer();
  }

  cancelSession(id: string): Promise<CancelResponse> {
    return this.request('POST', `/api/sessions/${encodeURIComponent(id)}/cancel`);
  }

  handoffSession(
    id: string,
    model?: string,
    overrideCurrent?: boolean,
  ): Promise<import('./types').HandoffResponse> {
    const body: Record<string, unknown> = {};
    if (model) body.model = model;
    if (overrideCurrent) body.override_current = true;
    return this.request(
      'POST',
      `/api/sessions/${encodeURIComponent(id)}/handoff`,
      body,
      MODEL_ACTION_TIMEOUT_MS,
    );
  }

  async handoffSessionStream(
    id: string,
    model: string | undefined,
    onEvent: (event: import('./types').HandoffStreamEvent) => void,
    overrideCurrent?: boolean,
  ): Promise<import('./types').HandoffResponse> {
    const body: Record<string, unknown> = {};
    if (model) body.model = model;
    if (overrideCurrent) body.override_current = true;
    const response = await this.send(
      'POST',
      `/api/sessions/${encodeURIComponent(id)}/handoff/stream`,
      body,
      MODEL_ACTION_TIMEOUT_MS,
      'application/x-ndjson',
    );
    let done: import('./types').HandoffResponse | null = null;
    const handleLine = (line: string) => {
      const trimmed = line.trim();
      if (!trimmed) return;
      const event = JSON.parse(trimmed) as import('./types').HandoffStreamEvent;
      onEvent(event);
      if (event.type === 'error') throw new Error(event.message);
      if (event.type === 'done') done = { session: event.session, summary: event.summary, model: event.model };
    };
    const reader = response.body?.getReader();
    if (reader) {
      const decoder = new TextDecoder();
      let buffer = '';
      while (true) {
        const { value, done: streamDone } = await reader.read();
        if (value) buffer += decoder.decode(value, { stream: !streamDone });
        let nl = buffer.indexOf('\n');
        while (nl !== -1) {
          handleLine(buffer.slice(0, nl));
          buffer = buffer.slice(nl + 1);
          nl = buffer.indexOf('\n');
        }
        if (streamDone) break;
      }
      if (buffer.trim()) handleLine(buffer);
    } else {
      for (const line of (await response.text()).split('\n')) handleLine(line);
    }
    if (!done) throw new Error('Handoff stream ended before completing');
    return done;
  }

  getHandoffModel(session?: string): Promise<import('./types').HandoffModelPreference> {
    const query = session ? `?session=${encodeURIComponent(session)}` : '';
    return this.request('GET', `/api/handoff/model${query}`);
  }

  setHandoffModel(model: string | null): Promise<import('./types').HandoffModelPreference> {
    return this.request('PUT', '/api/handoff/model', { model });
  }

  /** How many utility model calls the daemon runs at once. */
  getUtilityConcurrency(): Promise<{ limit: number }> {
    return this.request('GET', '/api/utility/concurrency');
  }

  setUtilityConcurrency(limit: number): Promise<{ limit: number }> {
    return this.request('PUT', '/api/utility/concurrency', { limit });
  }

  /** Skills an `@name` mention resolves to in the session's project (`GET /api/skills`). */
  listSkills(sessionId: string): Promise<SkillEntry[]> {
    return this.request('GET', `/api/skills?session_id=${encodeURIComponent(sessionId)}`);
  }

  /** Agent profiles discovered for the session's project (`GET /api/agents`). */
  listAgents(sessionId: string): Promise<AgentEntry[]> {
    return this.request('GET', `/api/agents?session_id=${encodeURIComponent(sessionId)}`);
  }

  /**
   * MCP servers configured for the session's project. By default the daemon
   * answers from its last discovery (or config parsing, `not started`) and
   * never starts a server. `refresh` runs real discovery — it connects to and
   * spawns every enabled server (rate-limited daemon-side to once per 10 s),
   * so only call it on an explicit user action. `auto` (sent when a session
   * is opened) discovers only when the daemon has no cached result for the
   * workspace or it is older than 10 minutes.
   */
  listSessionMcp(sessionId: string, mode: McpReadMode = 'cached'): Promise<McpServerStatus[]> {
    const query = mode === 'refresh' ? '?refresh=1' : mode === 'auto' ? '?auto=1' : '';
    return this.request('GET', `/api/sessions/${encodeURIComponent(sessionId)}/mcp${query}`, undefined, 60_000);
  }

  /** Background processes started in the session, newest first. */
  listSessionProcesses(sessionId: string): Promise<BackgroundProcess[]> {
    return this.request('GET', `/api/sessions/${encodeURIComponent(sessionId)}/processes`);
  }

  /** The last `tailBytes` of a background process log. */
  getProcessLog(id: string, tailBytes = 65_536): Promise<ProcessLogResponse> {
    return this.request('GET', `/api/processes/${encodeURIComponent(id)}/log?tail_bytes=${tailBytes}`, undefined, 30_000);
  }

  /** Stops a native background process (409 when not killable or not running). */
  killProcess(id: string): Promise<BackgroundProcess> {
    return this.request('POST', `/api/processes/${encodeURIComponent(id)}/kill`, undefined, 30_000);
  }

  listModels(): Promise<ModelInfo[]> {
    return this.request('GET', '/api/models');
  }

  /** Re-discover gateway models and persist the catalog cache. */
  refreshModels(): Promise<{ refreshed: boolean; modelCount: number; warning?: string | null }> {
    return this.request('POST', '/api/models/refresh', undefined, 60_000);
  }

  /** Favorite (pinned) model ids, stored by base id without effort suffix. */
  async getFavoriteModels(): Promise<string[]> {
    const data = await this.request<{ models?: string[] }>('GET', '/api/models/favorites');
    return data?.models ?? [];
  }

  /** Replaces the favorite model list; returns the server's deduped/trimmed list. */
  async setFavoriteModels(ids: string[]): Promise<string[]> {
    const data = await this.request<{ models?: string[] }>('PUT', '/api/models/favorites', { models: ids });
    return data?.models ?? ids;
  }

  /** Devices paired through the relay (§6.4); works locally and over the relay. */
  listRelayDevices(): Promise<RelayDevice[]> {
    return this.request('GET', '/api/v1/relay/devices');
  }

  /** This daemon's own relay link (`state` is `disabled` when no relay is configured). */
  getRelayStatus(): Promise<RelayStatus> {
    return this.request('GET', '/api/v1/relay/status');
  }

  revokeRelayDevice(id: string): Promise<void> {
    return this.request('DELETE', `/api/v1/relay/devices/${encodeURIComponent(id)}`);
  }

  // --- Automations (scheduled prompts; see api/automationTypes.ts) ---------

  async listAutomations(projectId?: string, targetBotId?: string): Promise<Automation[]> {
    const parts: string[] = [];
    if (projectId) parts.push(`project_id=${encodeURIComponent(projectId)}`);
    if (targetBotId) parts.push(`target_bot_id=${encodeURIComponent(targetBotId)}`);
    const query = parts.length > 0 ? `?${parts.join('&')}` : '';
    const body = await this.request<{ automations: Automation[] }>('GET', `/api/automations${query}`);
    return body?.automations ?? [];
  }

  getAutomation(id: string): Promise<Automation> {
    return this.request('GET', `/api/automations/${encodeURIComponent(id)}`);
  }

  createAutomation(body: AutomationInput): Promise<Automation> {
    return this.request('POST', '/api/automations', body);
  }

  updateAutomation(id: string, body: AutomationPatch): Promise<Automation> {
    return this.request('PATCH', `/api/automations/${encodeURIComponent(id)}`, body);
  }

  deleteAutomation(id: string): Promise<void> {
    return this.request('DELETE', `/api/automations/${encodeURIComponent(id)}`);
  }

  async runAutomation(id: string): Promise<AutomationRun> {
    const body = await this.request<{ run: AutomationRun }>('POST', `/api/automations/${encodeURIComponent(id)}/run`);
    return body.run;
  }

  async listAutomationRuns(id: string, limit = 20): Promise<AutomationRun[]> {
    const body = await this.request<{ runs: AutomationRun[] }>(
      'GET',
      `/api/automations/${encodeURIComponent(id)}/runs?limit=${limit}`,
    );
    return body?.runs ?? [];
  }

  previewSchedule(schedule: Schedule): Promise<SchedulePreview> {
    return this.request('POST', '/api/automations/preview', { schedule });
  }

  /** Current Antigravity quota snapshot. Plain GET; works over relay transport automatically. */
  getAntigravityQuota(): Promise<AntigravityQuotaSnapshot> {
    return this.request('GET', '/api/antigravity/quota');
  }

  /** Current Claude subscription usage (5-hour / weekly limits), same snapshot shape as Antigravity. */
  getClaudeQuota(force?: boolean): Promise<AntigravityQuotaSnapshot> {
    return this.request('GET', force ? '/api/claude/quota?force=1' : '/api/claude/quota');
  }

  /** Current Codex (ChatGPT plan) usage windows, same snapshot shape as Claude. */
  getCodexQuota(): Promise<AntigravityQuotaSnapshot> {
    return this.request('GET', '/api/codex/quota');
  }

  /** Current OpenCode Go usage windows for `model` (any id form; the server normalises it). */
  getOpenCodeQuota(model: string): Promise<AntigravityQuotaSnapshot> {
    return this.request('GET', `/api/opencode/quota?model=${encodeURIComponent(model)}`);
  }

  // --- Project-scoped terminals --------------------------------------------

  listTerminals(projectId: string): Promise<import('./terminals').TerminalRecord[]> {
    return this.request('GET', `/api/projects/${encodeURIComponent(projectId)}/terminals`);
  }

  createTerminal(
    projectId: string,
    body?: import('./terminals').CreateTerminalRequest,
  ): Promise<import('./terminals').TerminalRecord> {
    return this.request('POST', `/api/projects/${encodeURIComponent(projectId)}/terminals`, body ?? {});
  }

  updateTerminal(
    id: string,
    body: import('./terminals').UpdateTerminalRequest,
  ): Promise<import('./terminals').TerminalRecord> {
    return this.request('PATCH', `/api/terminals/${encodeURIComponent(id)}`, body);
  }

  deleteTerminal(id: string): Promise<void> {
    return this.request('DELETE', `/api/terminals/${encodeURIComponent(id)}`);
  }

  // --- Long-term memory & reflection (see api/memoryTypes.ts) --------------

  getMemorySettings(): Promise<ReflectionSettings> {
    return this.request('GET', '/api/memory/settings');
  }

  getQuotaWarmupSettings(): Promise<QuotaWarmupSettings> {
    return this.request('GET', '/api/antigravity/quota-warmup');
  }

  updateQuotaWarmupSettings(settings: QuotaWarmupSettings): Promise<QuotaWarmupSettings> {
    return this.request('PUT', '/api/antigravity/quota-warmup', settings);
  }

  getUsage(): Promise<UsageOverview> {
    return this.request('GET', usageRoutes.overview());
  }

  refreshUsage(): Promise<UsageOverview>;
  refreshUsage(provider: UsageProviderId): Promise<ProviderUsage>;
  refreshUsage(provider?: UsageProviderId): Promise<UsageOverview | ProviderUsage> {
    if (provider !== undefined) {
      return this.request('POST', usageRoutes.refresh(provider));
    }
    return this.request('POST', usageRoutes.refreshAll());
  }

  getUsageHistory(query: UsageHistoryQuery): Promise<UsageHistory> {
    return this.request('GET', usageRoutes.history(query));
  }

  updateMemorySettings(settings: ReflectionSettings): Promise<ReflectionSettings> {
    return this.request('PUT', '/api/memory/settings', settings);
  }

  triggerMemoryReflection(): Promise<{ started: boolean }> {
    return this.request('POST', '/api/memory/reflect');
  }

  async listMemoryRuns(limit = 5): Promise<ReflectionRunRecord[]> {
    const body = await this.request<{ runs: ReflectionRunRecord[] }>(
      'GET',
      `/api/memory/runs?limit=${encodeURIComponent(String(limit))}`,
    );
    return body?.runs ?? [];
  }

  async listMemories(query: ListMemoriesQuery = {}): Promise<MemoryRecord[]> {
    const params = new URLSearchParams();
    if (query.scope) params.set('scope', query.scope);
    if (query.project_id) params.set('project_id', query.project_id);
    if (query.status) params.set('status', query.status);
    if (query.kind) params.set('kind', query.kind);
    if (query.q?.trim()) params.set('q', query.q.trim());
    if (query.limit !== undefined) params.set('limit', String(query.limit));
    if (query.offset !== undefined) params.set('offset', String(query.offset));
    const qs = params.toString();
    const body = await this.request<{ memories: MemoryRecord[] }>('GET', `/api/memories${qs ? `?${qs}` : ''}`);
    return body?.memories ?? [];
  }

  createMemory(body: CreateMemoryInput): Promise<MemoryRecord> {
    return this.request('POST', '/api/memories', body);
  }

  updateMemory(id: string, body: UpdateMemoryInput): Promise<MemoryRecord> {
    return this.request('PATCH', `/api/memories/${encodeURIComponent(id)}`, body);
  }

  deleteMemory(id: string): Promise<void> {
    return this.request('DELETE', `/api/memories/${encodeURIComponent(id)}`);
  }
}
