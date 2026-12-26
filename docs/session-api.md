# Protected Session API

The versioned session API is available under `/api/v1`. It creates idle sessions, submits messages, and waits for the complete session tree to stop processing.

Set `MAHCODE_API_TOKEN` in the daemon environment before starting Mahcode. Every `/api/v1/*` request must send `Authorization: Bearer <token>`. Without a token, the versioned API returns `503 api_token_required`. A non-loopback bind requires the token at startup and applies bearer authentication to every `/api/*` endpoint, including legacy REST, WebSocket, and MCP routes. The default loopback bind preserves unauthenticated local UI/TUI routes; the versioned API remains protected.

The bearer token does not encrypt traffic. For remote access, keep Mahcode behind HTTPS termination on a trusted reverse proxy or private VPN, and do not expose the daemon directly to an untrusted network.

By default the daemon does not enable cross-origin browser access. In loopback mode, browser requests with an `Origin` must match the request host, use HTTP, and use `localhost` or a loopback IP, which blocks DNS-rebinding hostnames; local non-browser clients may omit `Origin`. On remote binds, API requests also require the bearer token. The daemon does not use `X-Forwarded-Proto` for Origin validation.

## Cross-origin clients (web, Capacitor/Android, Vite dev)

The Web UI served by the daemon itself at `/` is same-origin and needs no allowlist entry. Static files are served without a token on every bind; only `/api/*` is protected.

Set `MAHCODE_ALLOWED_ORIGINS` to a comma-separated list of exact origins, for example `https://localhost,capacitor://localhost,http://localhost:5173`. Matching is exact (case-insensitive, trailing `/` ignored), so non-HTTP schemes such as `capacitor://` work. The native macOS app ([`macos/`](../macos/README.md)) uses the origin `mahcode-app://app`, which is always allowed without listing it (web pages cannot send it, and token rules are unchanged). `*` means "any origin" and is honored only when `MAHCODE_API_TOKEN` is set; without a token it is ignored. Origins not on the list keep the default behavior (`403 cross_origin_request` for `/api/ws` and unsafe methods, no CORS headers).

For an allowlisted origin on any `/api/*` route:

- `OPTIONS` preflights return `204` without credentials, with `Access-Control-Allow-Origin: <origin>`, `Vary: Origin`, `Access-Control-Allow-Methods: GET, POST, PATCH, DELETE, OPTIONS`, `Access-Control-Allow-Headers: authorization, content-type`, and `Access-Control-Max-Age: 600`.
- Actual responses, including `401`/`503` errors, carry `Access-Control-Allow-Origin: <origin>` and `Vary: Origin`.
- When a token is configured, every `/api/*` request from that origin needs the bearer token, including legacy routes that same-origin loopback clients can call without one. Without a token (loopback dev setups) the origin is treated like same-origin; `/api/v1/*` still returns `503`.

Browsers cannot set `Authorization` on a WebSocket handshake, so `/api/ws` also accepts the token as a `Sec-WebSocket-Protocol` entry `mahcode.bearer.<token>`, sent alongside `mahcode.v1`, e.g. `new WebSocket(url, ["mahcode.v1", "mahcode.bearer." + token])`. The raw token is used, so it must contain only HTTP token characters (letters, digits, and ``!#$%&'*+-.^_`|~``). The server selects and echoes `mahcode.v1`.

An `?access_token=<token>` query parameter is **not** accepted (it was removed because query strings land in proxy and ingress access logs). Inbound WebSocket messages and frames are capped at 8 MiB.

Repeated authentication failures are throttled: after 10 `401` responses within 60 seconds from one client address, protected requests from that address receive `429 too_many_auth_failures` with `Retry-After` for 5 minutes. See [security.md](security.md) for how the client address is resolved behind a reverse proxy (`MAHCODE_TRUSTED_PROXIES`) and for the full hardening overview.

## Endpoints

| Method and path | Behavior |
| --- | --- |
| `POST /api/v1/sessions` | Create an empty, idle session. Body: `{"directory":"/path/to/project","model":"provider/model"}`. An omitted or empty directory uses the daemon user's home directory. An omitted or empty model uses the most recently selected session model, then the configured default. |
| `GET /api/v1/sessions?search=...&directory=...&status=...&limit=50&offset=0` | List and filter session status reports. Search matches session title, ID, or project path. Pages default to 50 results and cap at 200. |
| `GET /api/v1/sessions/{id}` | Return the full session status report. |
| `POST /api/v1/sessions/{id}/messages` | Submit a message and wait up to 90 seconds for the runner's `running` status acknowledgement. Body: `{"content":"...","model":"provider/model","message_id":"<uuid>"}`; model and message ID are optional. A UUID `Idempotency-Key` header may be used instead. Repeating the same ID and content returns the original acknowledgement without dispatching again; reusing an ID with different input returns 409. Returns HTTP 202 after start, or 504 with `status: "starting"` and the stable message ID if the start window expires. |
| `POST /api/v1/sessions/{id}/answer` | Answer the outstanding structured question and resume the same session. Body: `{"message_id":"<question-message-uuid>","call_id":"<question-call-id>","answer":"..."}`. Uses the same 90-second start acknowledgement window and returns 504 with the same stable question IDs if startup times out. |
| `GET /api/v1/sessions/{id}/wait?timeout=60` / `GET /api/v1/sessions/{id}/wait_idle` | Non-blocking event-driven wait until the session is no longer processing or halts for user input, or until the timeout expires (supports `timeout` in seconds or `timeout_ms` in milliseconds up to 600s / 10 minutes, default 60s). Repeated calls are safe. Project Bots are woken instead and do not wait (see [MCP interoperability](mcp-interoperability.md#project-bots-never-wait)). |
| `DELETE /api/v1/sessions/{id}` | Delete the session, descendants, database records, and transcript files. Returns 409 while any agent in the tree is active. |

The API does not expose run IDs. A message ID identifies the submitted user message and supports safe retries. `wait` returns the current status report and latest non-empty assistant response as `result`. It reports `idle` for a never-started session, `running` while the main agent, a descendant, or a pending background-reaction is active, `input_required` while a structured question awaits an answer, `cancelled` when the last run was cancelled, `completed` after successful work stops, and `failed` when the main run fails. Child failures remain visible in `agents.details` without poisoning later successful root runs. Provider retries and automatic compaction are part of active processing and do not complete the session. A new message after completion reuses the same session and starts processing again. While the session is busy, `POST /api/v1/sessions/{id}/messages` is rejected as busy instead of queueing; to correct a working agent, use the MCP `send_message` tool, which injects the message into the running turn (see [Sending to a busy session](mcp-interoperability.md#sending-to-a-busy-session)) or the websocket `steer` command.

Session records include a read-only `ttl_seconds` field (`null` = never expires). This API cannot set it. A TTL is set only through the MCP tools `create_session` / `set_session_ttl`, and the daemon's background sweeper deletes expired idle session trees through the same code path as `DELETE /api/v1/sessions/{id}`. See [Session TTL](mcp-interoperability.md#session-ttl-auto-delete).

## MCP server status (`GET /api/sessions/{id}/mcp`)

This UI endpoint (also used by the web/Mac Overview card and the TUI) returns `[{"name","source","status"}]` for the MCP servers configured for the session's workspace.

- **Default (no query): side-effect free.** The daemon answers from its cache of the last discovery for that workspace. Session turns and explicit refreshes fill that cache. If no discovery has run yet, it answers from config parsing alone: enabled servers report `status: "not started"`, and disabled or untrusted project-local servers report `disabled` / `blocked until this project is trusted; …`. It never connects to a server or spawns a process. So opening or switching sessions cannot launch stdio servers, which on macOS could raise "mahcode would like to control this Mac" prompts.
- **`?refresh=1` (or `true`/`yes`):** runs real discovery. The daemon connects to every enabled server and spawns the stdio ones, updates the cache, and returns fresh statuses (`connected; discovered N tools`, `unavailable: …`). Refreshes are rate-limited per workspace to one every 10 seconds; inside that window the cached result is returned. Clients must only send it on an explicit user action (Overview ⋮ → Refresh, or "Check now").
- **`?auto=1`:** sent by the web/Mac client when a session is opened (after a quick default read). Runs one live discovery only when the daemon has no cached result for the workspace or it is older than 10 minutes; otherwise answers from the cache without starting anything. `refresh` wins when both are set.
- Imported servers whose URL is this daemon's own endpoint (loopback host, the daemon's port, path `/api/mcp`, e.g. a Claude Code `local-mahcode` entry) are never connected; they report `skipped: points at this mahcode daemon`. Remote mahcode endpoints are kept.

After an upgrade, existing root-session model selections are timestamped from their last `updated_at` value as a one-time best-effort migration. Future selections record their own selection time; status changes do not make a model look newly selected.

## Message origin (cross-session messages)

A user message delivered by another session (MCP `send_message`, the `prompt` argument of MCP `create_session`, or a background subagent's task) is stamped with the sending session. `GET /api/sessions/{id}/messages` adds two fields to every message object: `origin_session_id` (string or `null`) and `origin_title` (the origin session's current title, or `null`). The `UserMessageAdded` WebSocket event carries the same two fields only when set. Clients label such messages "Task from <title>" or "Message from <title>".
