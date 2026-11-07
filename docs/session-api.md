# Protected Session API

The versioned session API is available under `/api/v1`. It creates idle sessions, submits messages, and waits for the complete session tree to stop processing.

Set `MAHCODE_API_TOKEN` in the daemon environment before starting Mahcode. Every `/api/v1/*` request must send `Authorization: Bearer <token>`. Without a token, the versioned API returns `503 api_token_required`. A non-loopback bind requires the token at startup and applies bearer authentication to every `/api/*` endpoint, including legacy REST, WebSocket, and MCP routes. The default loopback bind preserves unauthenticated local UI/TUI routes; the versioned API remains protected.

The bearer token does not encrypt traffic. For remote access, keep Mahcode behind HTTPS termination on a trusted reverse proxy or private VPN, and do not expose the daemon directly to an untrusted network.

The daemon does not enable cross-origin browser access. In loopback mode, browser requests with an `Origin` must match the request host, use HTTP, and use `localhost` or a loopback IP, which blocks DNS-rebinding hostnames; local non-browser clients may omit `Origin`. On remote binds, API requests also require the bearer token. The daemon does not use `X-Forwarded-Proto` for Origin validation.

## Endpoints

| Method and path | Behavior |
| --- | --- |
| `POST /api/v1/sessions` | Create an empty, idle session. Body: `{"directory":"/path/to/project","model":"provider/model"}`. An omitted or empty directory uses the daemon user's home directory. An omitted or empty model uses the most recently selected session model, then the configured default. |
| `GET /api/v1/sessions?search=...&directory=...&status=...&limit=50&offset=0` | List and filter session status reports. Search matches session title, ID, or project path. Pages default to 50 results and cap at 200. |
| `GET /api/v1/sessions/{id}` | Return the full session status report. |
| `POST /api/v1/sessions/{id}/messages` | Submit a message and wait up to 90 seconds for the runner's `running` status acknowledgement. Body: `{"content":"...","model":"provider/model","message_id":"<uuid>"}`; model and message ID are optional. A UUID `Idempotency-Key` header may be used instead. Repeating the same ID and content returns the original acknowledgement without dispatching again; reusing an ID with different input returns 409. Returns HTTP 202 after start, or 504 with `status: "starting"` and the stable message ID if the start window expires. |
| `POST /api/v1/sessions/{id}/answer` | Answer the outstanding structured question and resume the same session. Body: `{"message_id":"<question-message-uuid>","call_id":"<question-call-id>","answer":"..."}`. Uses the same 90-second start acknowledgement window and returns 504 with the same stable question IDs if startup times out. |
| `GET /api/v1/sessions/{id}/wait?timeout=60` / `GET /api/v1/sessions/{id}/wait_idle` | Non-blocking event-driven wait until the session is no longer processing or halts for user input, or until the timeout expires (supports `timeout` in seconds or `timeout_ms` in milliseconds up to 600s / 10 minutes, default 60s). Repeated calls are safe. |
| `DELETE /api/v1/sessions/{id}` | Delete the session, descendants, database records, and transcript files. Returns 409 while any agent in the tree is active. |

The API does not expose run IDs. A message ID identifies the submitted user message and supports safe retries. `wait` returns the current status report and latest non-empty assistant response as `result`. It reports `idle` for a never-started session, `running` while the main agent, a descendant, or a pending background-reaction is active, `input_required` while a structured question awaits an answer, `cancelled` when the last run was cancelled, `completed` after successful work stops, and `failed` when the main run fails. Child failures remain visible in `agents.details` without poisoning later successful root runs. Provider retries and automatic compaction are part of active processing and do not complete the session. A new message after completion reuses the same session and starts processing again.

After an upgrade, existing root-session model selections are timestamped from their last `updated_at` value as a one-time best-effort migration. Future selections record their own selection time; status changes do not make a model look newly selected.
