// ---------------------------------------------------------------------------
// Typed HTTP REST client for the mahcode-server Axum API.
//
// Every endpoint lives under `/api`. In development Vite proxies `/api`
// (including `/api/ws`) to http://127.0.0.1:4040; in production the frontend
// is served by the same daemon, so relative URLs resolve to the daemon
// directly. No `any` types are used anywhere in this layer.
// ---------------------------------------------------------------------------

import type {
  AgentInfo,
  ModelInfo,
  OverseerRunRecord,
  Project,
  Session,
  SessionStatus,
  TranscriptEntry,
  Message,
  WebFetchResponse,
  WebSearchResponse,
  WebStatus,
} from "../types"

const API_BASE = "/api"

interface RequestInitExtended extends RequestInit {
  body?: string
}

class ApiError extends Error {
  constructor(
    message: string,
    public readonly status: number,
    public readonly body?: unknown,
  ) {
    super(message)
    this.name = "ApiError"
  }
}

async function request<T>(input: RequestInfo | URL, init?: RequestInitExtended): Promise<T> {
  const response = await fetch(input, {
    headers: {
      "Content-Type": "application/json",
      ...(init?.headers ?? {}),
    },
    ...init,
  })

  if (!response.ok) {
    let body: unknown
    try {
      body = await response.json()
    } catch {
      body = undefined
    }
    const message =
      body !== null && typeof body === "object" && "error" in body
        ? String((body as { error: unknown }).error)
        : response.statusText
    throw new ApiError(message, response.status, body)
  }

  const contentType = response.headers.get("content-type") ?? ""
  if (contentType.includes("application/json")) {
    return (await response.json()) as T
  }
  return undefined as unknown as T
}

export const api = {
  /** GET /api/projects — list every registered project, oldest first. */
  fetchProjects: () => request<Project[]>(`${API_BASE}/projects`),

  /** POST /api/projects — register a new project. */
  createProject: (path: string, name: string) =>
    request<Project>(`${API_BASE}/projects`, {
      method: "POST",
      body: JSON.stringify({ path, name }),
    }),

  /** GET /api/projects/:id — get a single project by id. */
  fetchProject: (id: string) => request<Project>(`${API_BASE}/projects/${id}`),

  /** DELETE /api/projects/:id — delete a project and all its sessions. */
  deleteProject: (id: string) =>
    request<void>(`${API_BASE}/projects/${id}`, { method: "DELETE" }),

  /** GET /api/sessions — list sessions, optionally filtered by project/search. */
  fetchSessions: (params?: { project_id?: string; search?: string }) => {
    const query = new URLSearchParams()
    if (params?.project_id) query.set("project_id", params.project_id)
    if (params?.search) query.set("search", params.search)
    return request<Session[]>(`${API_BASE}/sessions?${query}`)
  },

  /** POST /api/sessions — create a new session. */
  createSession: (body: {
    project_id: string
    agent: string
    title?: string | null
    parent_session_id?: string | null
  }) => request<Session>(`${API_BASE}/sessions`, {
    method: "POST",
    body: JSON.stringify(body),
  }),

  /** GET /api/sessions/:id — get a session by id. */
  fetchSession: (id: string) => request<Session>(`${API_BASE}/sessions/${id}`),

  /** PATCH /api/sessions/:id — update a session's title and/or status. */
  updateSession: (id: string, body: { title?: string | null; status?: SessionStatus }) =>
    request<Session>(`${API_BASE}/sessions/${id}`, {
      method: "PATCH",
      body: JSON.stringify(body),
    }),

  /** DELETE /api/sessions/:id — delete a session and everything it owns. */
  deleteSession: (id: string) =>
    request<void>(`${API_BASE}/sessions/${id}`, { method: "DELETE" }),

  /** GET /api/sessions/:id/messages — list persisted messages, oldest first. */
  fetchMessages: (id: string) => request<Message[]>(`${API_BASE}/sessions/${id}/messages`),

  /** GET /api/sessions/:id/transcript — read JSONL transcript steps. */
  fetchTranscript: (id: string) => request<TranscriptEntry[]>(`${API_BASE}/sessions/${id}/transcript`),

  /** POST /api/sessions/:id/cancel — request cancellation of the active turn. */
  cancelSession: (id: string) =>
    request<{ cancelled: boolean; session_id: string }>(`${API_BASE}/sessions/${id}/cancel`, {
      method: "POST",
    }),

  /** GET /api/sessions/:id/overseer/runs — overseer run history, newest first. */
  fetchOverseerRuns: (id: string, limit?: number) => {
    const query = limit !== undefined ? `?limit=${limit}` : ""
    return request<OverseerRunRecord[]>(`${API_BASE}/sessions/${id}/overseer/runs${query}`)
  },

  /** GET /api/models — configured models and provider status. */
  fetchModels: () => request<ModelInfo[]>(`${API_BASE}/models`),

  /** GET /api/agents — discovered agents. */
  fetchAgents: () => request<AgentInfo[]>(`${API_BASE}/agents`),

  /** GET /api/health — liveness check returning the daemon version. */
  fetchHealth: () => request<{ status: string; version: string }>(`${API_BASE}/health`),

  /** GET /api/web/status — availability of the managed web search provider. */
  fetchWebStatus: () => request<WebStatus>(`${API_BASE}/web/status`),

  /** POST /api/web/search — search the web and return ranked sources. */
  searchWeb: (query: string, limit?: number) =>
    request<WebSearchResponse>(`${API_BASE}/web/search`, {
      method: "POST",
      body: JSON.stringify({ query, ...(limit === undefined ? {} : { limit }) }),
    }),

  /** POST /api/web/fetch — read a page, optionally continuing from an offset. */
  fetchWebPage: (url: string, offset?: number, maxChars?: number) =>
    request<WebFetchResponse>(`${API_BASE}/web/fetch`, {
      method: "POST",
      body: JSON.stringify({
        url,
        ...(offset === undefined ? {} : { offset }),
        ...(maxChars === undefined ? {} : { max_chars: maxChars }),
      }),
    }),

  /** POST /api/web/screenshot — capture a page and return its PNG bytes. */
  fetchWebScreenshot: async (url: string, fullPage = false): Promise<Blob> => {
    const response = await fetch(`${API_BASE}/web/screenshot`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ url, full_page: fullPage }),
    })
    if (!response.ok) {
      let body: unknown
      try {
        body = await response.json()
      } catch {
        body = undefined
      }
      const message = body !== null && typeof body === "object" && "error" in body
        ? String((body as { error: unknown }).error)
        : response.statusText
      throw new ApiError(message, response.status, body)
    }
    return response.blob()
  },
}

export { ApiError }
