# Task: Implement Unit 5.1 — `mahcode-server` Crate Setup & SQLite Persistence Engine

## Objective
Set up the `mahcode-server` crate and implement the centralized SQLite persistence engine in `crates/mahcode-server/src/db.rs` with its sibling tests in `crates/mahcode-server/src/db_tests.rs`. This provides durable WAL-mode storage for projects, sessions, transcripts (messages + thinking CoT), tool invocations, and overseer execution records per the architecture specification.

## Scope of Work

1. **Workspace Root `Cargo.toml`:**
   - Add `"crates/mahcode-server"` to `workspace.members` and `default-members`.

2. **Crate Configuration (`crates/mahcode-server/Cargo.toml`):**
   - Package name: `mahcode-server`
   - Dependencies:
     - `mahcode-core = { path = "../mahcode-core" }`
     - `mahcode-tools = { path = "../mahcode-tools" }`
     - `mahcode-provider = { path = "../mahcode-provider" }`
     - `mahcode-agent = { path = "../mahcode-agent" }`
     - `rusqlite = { workspace = true }`
     - `tokio = { workspace = true }`
     - `serde = { workspace = true }`
     - `serde_json = { workspace = true }`
     - `thiserror = { workspace = true }`
     - `anyhow = { workspace = true }`
     - `tracing = { workspace = true }`
     - `chrono = { workspace = true }`
     - `uuid = { workspace = true }`
   - Dev-dependencies:
     - `tempfile = { workspace = true }`

3. **Crate Root & Error Module:**
   - `crates/mahcode-server/src/lib.rs` (public exports, re-exports)
   - `crates/mahcode-server/src/error.rs` (`ServerError` enum deriving `thiserror::Error`)
   - `crates/mahcode-server/src/lib_tests.rs` (sibling tests for error conversion & exports)

4. **SQLite Persistence Engine (`crates/mahcode-server/src/db.rs`):**
   - `ProjectRecord`: `id: String`, `path: String`, `name: String`, `created_at: DateTime<Utc>`
   - `Database`:
     - Mutex or thread-safe connection wrapper: `std::sync::Mutex<rusqlite::Connection>` or `rusqlite::Connection`.
     - `open(path: impl AsRef<Path>) -> Result<Self, ServerError>`:
       - Sets `PRAGMA journal_mode = WAL;`
       - Sets `PRAGMA synchronous = NORMAL;`
       - Sets `PRAGMA foreign_keys = ON;`
       - Sets `PRAGMA busy_timeout = 5000;`
       - Executes DDL schema:
         - `projects` (`id TEXT PRIMARY KEY, path TEXT NOT NULL UNIQUE, name TEXT NOT NULL, created_at INTEGER NOT NULL`)
         - `sessions` (`id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE, parent_session_id TEXT REFERENCES sessions(id) ON DELETE CASCADE, agent TEXT NOT NULL, title TEXT, status TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL`)
         - `messages` (`id TEXT PRIMARY KEY, session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE, role TEXT NOT NULL, content TEXT NOT NULL, thinking TEXT, token_usage TEXT, created_at INTEGER NOT NULL`)
         - `tool_calls` (`id TEXT PRIMARY KEY, session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE, message_id TEXT REFERENCES messages(id) ON DELETE CASCADE, tool_name TEXT NOT NULL, arguments TEXT NOT NULL, result TEXT, is_error INTEGER NOT NULL DEFAULT 0, duration_ms INTEGER, created_at INTEGER NOT NULL`)
         - `overseer_runs` (`id TEXT PRIMARY KEY, session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE, recipe TEXT NOT NULL, trigger TEXT NOT NULL, messages_digested INTEGER NOT NULL, thinking TEXT, action_taken TEXT NOT NULL, tool_calls TEXT, duration_ms INTEGER NOT NULL, created_at INTEGER NOT NULL`)
     - `open_in_memory() -> Result<Self, ServerError>` (for fast isolated tests).
     - Methods:
       - Projects: `insert_project`, `get_project_by_id`, `get_project_by_path`, `list_projects`
       - Sessions: `insert_session`, `get_session`, `list_sessions(project_id: Option<&str>)`, `update_session_status`, `update_session_title`, `delete_session`
       - Messages: `insert_message`, `list_messages(session_id: &SessionId)`
       - Tool calls: `insert_tool_call`, `list_tool_calls(session_id: &SessionId)`
       - Overseer runs: `insert_overseer_run`, `list_overseer_runs(session_id: Option<&SessionId>, limit: Option<usize>)`

5. **Sibling Test File (`crates/mahcode-server/src/db_tests.rs`):**
   - Test `open_in_memory` initializes PRAGMAs and creates tables.
   - Test project CRUD operations (insert, lookup by id and path, duplicate path error).
   - Test session CRUD operations (insert, get, list all, list by project, rename title, update status).
   - Test subagent hierarchical session tracking (`parent_session_id`).
   - Test message persistence with thinking traces and token usage JSON.
   - Test tool call persistence and query.
   - Test overseer run record persistence and filtering by session.
   - Test foreign key cascade: deleting a project deletes sessions and associated messages/tools/overseer runs.

6. **Ground Rules:**
   - Pure Rust (2024 edition).
   - Hard cap 1,000 lines per file; target 300–600 lines.
   - Sibling test files `db_tests.rs`, `lib_tests.rs`, never inline at the bottom of implementation files.
   - All workspace gates must pass:
     `cargo check --workspace`
     `cargo test --workspace`
     `cargo clippy --workspace --all-targets -- -D warnings`
