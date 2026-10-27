# Task: Implement Unit 5.3 — Axum REST API Routes & Session Controller

## Objective
Implement Axum REST API routes and the HTTP application router in `crates/mahcode-server/src/routes.rs` with sibling tests in `crates/mahcode-server/src/routes_tests.rs`. This provides endpoints for managing projects, sessions, messages, cancellation, compaction, models, agents, and overseer runs.

## Scope of Work

1. **State & Architecture:**
   - `AppState`:
     - `db: Arc<Database>`
     - `transcript_mgr: Arc<TranscriptManager>`
     - `active_cancellations: Arc<RwLock<HashMap<SessionId, CancellationToken>>>`
     - Optional handles: `provider: Option<Arc<dyn LlmProvider>>`, `event_bus: EventBus`
   - `build_router(state: AppState) -> axum::Router`:
     - Applies `tower_http::cors::CorsLayer::permissive()`
     - Routes:
       - `GET /api/health` -> `{"status": "ok", "version": "0.1.0"}`
       - Projects:
         - `GET /api/projects` -> list projects
         - `POST /api/projects` -> register project (`CreateProjectRequest { path, name }`)
         - `GET /api/projects/:id` -> get project details
       - Sessions:
         - `GET /api/sessions` -> list sessions (query params: `project_id`, `search`)
         - `POST /api/sessions` -> create session (`CreateSessionRequest { project_id, agent, title, parent_session_id }`)
         - `GET /api/sessions/:id` -> get session
         - `PATCH /api/sessions/:id` -> update session title or status (`UpdateSessionRequest { title, status }`)
         - `DELETE /api/sessions/:id` -> delete session
       - Messages & Transcripts:
         - `GET /api/sessions/:id/messages` -> list messages from DB
         - `GET /api/sessions/:id/transcript` -> read steps from JSONL transcript
       - Session Control:
         - `POST /api/sessions/:id/cancel` -> cancels active `CancellationToken` for the session
       - Overseer Runs:
         - `GET /api/sessions/:id/overseer/runs` -> query overseer run history (with optional limit)
       - Models & Registry:
         - `GET /api/models` -> returns configured models and provider status
         - `GET /api/agents` -> returns discovered agents

2. **Sibling Test File:** `crates/mahcode-server/src/routes_tests.rs`
   - Uses `tower::ServiceExt::oneshot` to test the `Router` directly without binding to network ports:
     - Test `GET /api/health` returns 200 and version info.
     - Test project registration and retrieval (`POST /api/projects`, `GET /api/projects`).
     - Test session lifecycle (`POST /api/sessions`, `GET /api/sessions`, `PATCH /api/sessions/:id`, `DELETE /api/sessions/:id`).
     - Test session filtering by `project_id`.
     - Test message listing for a session.
     - Test cancel endpoint registers and triggers cancellation.
     - Test overseer run endpoint returns persisted run records.
     - Test 404 for unknown session / project IDs.

3. **Crate Root Integration:** `crates/mahcode-server/src/lib.rs`
   - `pub mod routes;`
   - Re-exports: `AppState`, `build_router`.
   - `#[cfg(test)] mod routes_tests;`

4. **Ground Rules:**
   - Pure Rust (2024 edition).
   - Target 300–600 lines per file; hard cap 1,000 lines.
   - Sibling test file `routes_tests.rs`.
   - All workspace gates pass: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`.
