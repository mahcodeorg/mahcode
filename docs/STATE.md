# Project State: `mahcode`

**Current Status:** Phase 11 in progress — Unit 11.16 delivered; Cross-Device Session Model Normalization & Synchronization Fix (2026-11-15).

**Latest Update (2026-11-15):** Unit 11.16 fixes cross-device session model hydration and validation:
- **Cross-Device Session Model Validation (`frontend`)**:
  - In `SessionView.tsx`, updated `pickDefaultModel`'s `isAvailable` validator to parse model effort suffixes (`parseModelEffort(id).baseId`).
  - Previously, when a session had a model with an effort suffix stored in the database (e.g. `opencode-go/glm-5.3-flash#high`), `models.some((m) => m.id === id)` evaluated to `false` because the catalog contained the base ID `opencode-go/glm-5.3-flash`. This caused other devices (like the Android phone) opening the session to reject the session's model and fall back to their own local storage default (e.g. `Mimo v2.5 pro Low`).
  - Now, `isAvailable` correctly checks both exact ID and base ID against the catalog, preserving the session's active model across all devices.
  - In `SessionView.tsx`, updated `modelInfo` and `modelWindow` lookups to resolve base ID, ensuring context window tokens and model metadata are always populated even when effort variants are selected.
  - In `ModelPicker.tsx`, updated `shortModelName` to check `baseModel` for clean display names.
- **Verification & Deployment**:
  - Frontend vitest: 58 test files, 424 tests passing.
  - Built and deployed fresh Android APK to connected device (`SM-S928B - 17`) via Gradle.
  - Rebuilt and re-signed macOS native thin client (`/Applications/mahcode.app`).
  - Committed and pushed cleanly to `main`.
- **Multi-Engine CLI Autonomous Dispatcher (`mahcode-server`)**:
  - Replaced hardcoded `is_antigravity` checks with generalized `detect_external_engine` and `ExternalEngineKind` enum (`Antigravity`, `ClaudeCode`).
  - Added discovery and turn dispatch for Claude Code CLI (`claude` binary) with automatic conversation resume (`claude:sessionId`) and conversation preamble synchronization alongside Antigravity (`agy:sessionId`).
  - Strict fallback to native LLM execution (`SessionRunner`) for all standard provider models (`opencode-go/*`, `wirellm/*`, `anthropic/*`).
- **Catalog Stale Model Pruning (`mahcode-server`)**:
  - In `daemon.rs` and `model_cache.rs`, replaced append-only insertions (`for model in fresh { map.insert(...) }`) with atomic map replacement (`*map = fresh;`).
  - Guarantees models decommissioned or removed upstream (such as deleted OpenCode or WireLLM models) are pruned from both daemon memory and `model_catalog_cache.json`.
- **Single-Click Selection & Mobile Touch Scrolling (`frontend`)**:
  - In `ModelPicker.tsx` and `ReasoningPicker.tsx`, removed `onMouseDown` and `onPointerDown` with `preventDefault()`, which were interfering with browser click events, search input blurring, and touch scroll gestures.
  - Standardized on native `onClick` for reliable single-click model selection across macOS app (WKWebView), desktop browsers, and Android touch taps.
  - Added `touch-pan-y overscroll-contain` to the popover list container and expanded mobile bottom sheet max-height to `85dvh`.
  - In `ModelPicker.tsx`, ensured selecting any reasoning-capable model automatically defaults to `high` (or `available[0]`) so the `ReasoningPicker` chip immediately renders in the composer bar.
- **Verification & Deployment**:
  - Built and deployed fresh Android APK to connected device (`SM-S928B - 17`) via Gradle.
  - Rebuilt and re-signed macOS native thin client (`/Applications/mahcode.app`).
  - `cargo check --workspace` (0 errors), `cargo test --workspace` (all tests passing), `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings).
  - All files strictly < 1,000 lines.
  - Local daemon and `mc` binary rebuilt and running at PID 98307.
- **Instant Single-Click Model Selection (`frontend`)**:
  - Bound `onPointerDown={(e) => { e.preventDefault(); choose(model.id); }}` on `ModelPicker` options.
  - Fixes blur layout shift between `mousedown` and `mouseup` caused by the search `<input>` losing focus, ensuring options are chosen on the very first click without requiring a double-click.
- **Reasoning Picker Availability Guarantee (`frontend`)**:
  - Extended `getAvailableEfforts` in `models.ts` with known reasoning model family fallbacks (`glm-5.3*`, `deepseek-v4*`, `kimi-k3*` -> `['low', 'high', 'xhigh']`; `gemini*` -> `['low', 'medium', 'high']`).
  - Ensures `ReasoningPicker` renders reliably even if the catalog is cold, lagging, or cached before remote capability hydration.
- **Automatic Multi-Trigger Catalog Polling (`frontend`)**:
  - Added multi-trigger model revalidation in `useWorkspaceData.ts`: refreshes on WebSocket reconnect (`socket.onState('open')`), document visibility/focus changes, and on a 30s background interval.
  - Guarantees the browser's model catalog stays in sync with daemon updates without needing manual browser reloads.
- **Verification**:
  - Frontend vitest: 58 test files, 424 tests passing.
  - Built bundle and reinstalled `mc` via `./scripts/daemon.sh build`, restarted daemon on PID 31506.
- **Model Effort Normalization & Availability (`mahcode-server`)**:
  - Updated `strip_model_effort_suffix` in `routes.rs` to strip hyphenated reasoning effort suffixes (`-high`, `-low`, `-medium`, `-xhigh`, `-max`, `-none`) in addition to `#` and `:`.
  - Fixed `model_is_available`, `discovered_model`, and `model_context_window` rejecting valid models with effort suffixes (e.g. `opencode-go/glm-5.3-flash-medium` or `opencode-go/deepseek-v4.1-flash-medium` returning `bad request: model '...' is not configured`).
  - Added unit test coverage in `routes_model_metadata_tests.rs`.
- **Structured Reasoning Capabilities & Catalog Enrichment (`mahcode-provider`)**:
  - Updated `OpenAiModelCapabilities` in `model_catalog.rs` to support structured `reasoning: { "supported": true, "effort": [...] }` returned by OpenCode Go inference endpoints.
  - Resolved `RawReasoningOption` parsing `values: Vec<Option<String>>` in `model_registry.rs` to gracefully handle `null` entries in `models.json` (e.g. `sarvam-30b`), enabling full catalog indexing without deserialization failures.
  - Added unit test in `model_catalog_tests.rs` for structured OpenCode reasoning capability discovery.
- **Frontend Effort Resolution & Picker Filtering (`frontend`)**:
  - In `ModelPicker.tsx`, guarded `choose` so effort is only carried over to models that support reasoning (`getAvailableEfforts(id, models).length > 0`), choosing best/first available effort when transitioning models.
  - In `models.ts`, updated `resolveModelForEffort` to map `xhigh` to provider-native `max` when supported.
- **Verification**:
  - `cargo check --workspace` (0 errors)
  - `cargo test --workspace` (1,300+ tests passing)
  - `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings)
  - Line count audit: all `.rs` files strictly < 1,000 lines
  - Frontend vitest: 58 test files, 424 tests passing.
  - Built and installed local `mc` via `./scripts/daemon.sh build`, restarted daemon via `mahcode server restart`.
- **Dynamic Model Metadata Registry (`mahcode-provider`)**:
  - Implemented `model_registry.rs` (+ `model_registry_tests.rs`): resolves capabilities without hardcoding model names or providers.
  - Checks local cache (`~/.cache/mahcode/models.json` or `~/.cache/opencode/models.json`) or remote `https://models.opencode.ai/api.json` with local persistence.
  - Exposes `lookup_model_metadata(model_id: &str) -> Option<ModelMetadata>` with `reasoning`, `reasoning_efforts`, `context_window_tokens`, and `display_name`.
  - Normalizes queries by stripping provider prefixes, effort suffixes (`#high`, `:high`, `-high`), and canonical model IDs.
- **Dynamic Catalog Enrichment & Discovery (`mahcode-provider`)**:
  - Extended `DiscoveredModel` with `reasoning: bool` and `reasoning_efforts: Vec<String>`.
  - Updated `discover_gateway_provider_models` to deserialize endpoint capabilities (e.g. `opencode-go`) and fallback to `lookup_model_metadata`.
  - Updated `friendly_name_for_model` and `context_window_for_model` to dynamically consult `lookup_model_metadata` before static fallbacks.
  - Extended `ThinkingConfig` with `pub effort: Option<String>`.
  - In `OpenAiProvider::build_request_body`: forwards `tc.effort` (`low`, `medium`, `high`, `xhigh`/`max` -> `high`) or falls back to budget token mapping.
- **Server Dispatch & Routing (`mahcode-server` & `mahcode-agent`)**:
  - Extended `ModelInfo` with `reasoning: bool` and `reasoning_efforts: Vec<String>` (camelCase).
  - In `list_models`, populates reasoning and effort options from `DiscoveredModel` and `lookup_model_metadata`.
  - In `model_is_available` and `resolve_provider_for_model`, strips `#effort` and `:effort` suffixes to match base models.
  - In `dispatch.rs`, parses `(base_model_id, effort)` and forwards `ThinkingConfig { effort, budget_tokens }` via `ContextConfig` to `SessionRunner` / `CompletionRequest`.
- **Reasoning Controls & Vitest Suite (`frontend`)**:
  - Added `reasoning` and `reasoningEfforts` to `ModelInfo` in `types.ts`.
  - Updated `models.ts`: `getAvailableEfforts` checks model capabilities first; `resolveModelForEffort` supports hash and hyphen variants; `cleanModelName` and `parseModelEffort` support `#`, `:`, and `-`.
  - `ReasoningPicker.tsx`: renders for models with reasoning efforts.
- **Verification**:
  - `cargo check --workspace` (0 errors)
  - `cargo test --workspace` (all tests passing)
  - `cargo clippy --workspace -- -D warnings` (0 warnings)
  - Line count audit: all `.rs` files strictly < 1,000 lines
  - Frontend vitest: 57 test files, 420 tests passing.

**Previous Update (2026-11-15):** Unit 11.5 fixes external turn steering and cancellation, auto-focus in model search, and introduces dedicated reasoning effort controls:
- **External Engine Steering & Cancellation (`mahcode-server`)**:
  - Registered `active_steers` in `dispatch_external.rs`. When a user steers an external engine session, the active runner receives the steer, acknowledges and persists it into the session, terminates the superseded CLI turn, preserves the accumulated tools and partial transcript, publishes `TurnCompleted` and `SessionStatusChanged { status: Idle }`, and immediately chains into the new turn with the user's steered prompt.
  - Fixed cancellation handling: when stopped, the partial assistant message with all completed tool calls is persisted to SQLite, `TurnCompleted` is emitted, and `active_cancellations` and `active_steers` are cleaned up.
- **Instant Client Stop & Queue Unblocking (`frontend`)**:
  - Updated `useSession.ts` to dispatch optimistic `session_status_changed` (idle) immediately upon clicking Stop alongside WebSocket command and REST fallback.
  - Ensures queued messages are unblocked and transition out of "Queued" without requiring manual reload.
- **Model Selector Focus & Reasoning Effort Selector (`frontend`)**:
  - Fixed focus in `ModelPicker.tsx`: opening the popover immediately focuses and selects the search input via `requestAnimationFrame`.
  - Added `frontend/src/lib/models.ts` (+ `models.test.ts`): groups model variants by base ID, cleaning duplicate reasoning levels from the main picker (e.g. `Gemini 3.8 Flash` instead of 3 separate rows).
  - Added `ReasoningPicker.tsx`: an easy, dedicated reasoning effort selector in the composer toolbar (`Low`, `Medium`, `High`, `Max`) with visual icons (`Zap`, `Brain`, `Sparkles`, `Flame`).
- **Verification**: `cargo check --workspace`, `cargo test --workspace` (447 server tests passing), `cargo clippy --workspace -- -D warnings`, line caps (<1,000 lines), frontend vitest (420 tests passing), web bundle built, macos app installed and refreshed.

**Previous Update (2026-11-15):** Unit 11.4 completes multi-turn session caching, prompt cache token telemetry, and external AG session linking:
- **Session Caching & Conversation Continuity (`mahcode-server`)**:
  - Extended SQLite session schema with `update_session_opencode_id` in `db.rs` to persist external conversation identifiers (`agy:<uuid>`).
  - Updated `dispatch_external.rs` to detect existing session bindings: uses `--conversation <uuid>` on subsequent turns instead of global `--continue`, ensuring strict per-session conversation isolation and multi-turn context retention.
  - Intercepts the engine `init` event and records newly initialized AG session UUIDs.
  - Parses engine execution usage telemetry (`input_tokens`, `output_tokens`, `cache_read_tokens`, `cache_write_tokens`, `reasoning_tokens`) from the `result` event and persists it on `TokenUsage` for accurate session accounting.
- **Desktop & Web Integration Refresh (`macos` & `frontend`)**:
  - Rebuilt web UI bundle and installed fresh `/Applications/mahcode.app` thin client with the official Google Antigravity vector asset.
  - Restarted live daemon and client; verified model search for "ant" dynamically lists all 19 discovered Antigravity models and reasoning effort variants.
  - Multi-turn live verification with `local-mahcode` MCP `send_message`: confirmed Turn 1 message dispatch and Turn 2 context recall ("What was the exact phrase you just replied with?").
- **Verification**: `cargo check --workspace`, `cargo test --workspace` (1,225+ tests passing across all crates), `cargo clippy --workspace -- -D warnings`, line caps (<1,000 lines), daemon reload, and live multi-turn execution.

**Previous Update (2026-11-15):** Unit 11.3 delivers automatic Antigravity detection, non-blocking dynamic model & effort discovery, and the official Google Antigravity SVG asset:
- **Automatic Detection & Dynamic Discovery (`mahcode-server`)**:
  - Added `crates/mahcode-server/src/antigravity_discovery.rs` (+ `antigravity_discovery_tests.rs`).
  - Detects if `agy` is installed by searching `$PATH`, `~/.local/bin/agy`, `/usr/local/bin/agy`, and `/opt/homebrew/bin/agy`.
  - Discovers models dynamically from `agy models` (non-blocking, async background scan with a 5s timeout).
  - Automatically parses all models and reasoning effort variants (e.g., `gemini-3.8-flash-high`, `gemini-3.8-flash-medium`, `gemini-3.8-flash-low`, `gemini-4-argon-high`, `claude-sonnet-5-5-high`, `gpt-oss-120b-medium`, etc.).
  - Completely removed hardcoded Antigravity models from `routes.rs` and `mcp_tools.rs`: models are loaded asynchronously into `state.discovered_models` in memory and persisted into `model_catalog_cache.json`.
  - Zero blocking I/O on UI or REST/MCP requests; non-installed environments show zero Antigravity models without warnings.
- **Model & Effort Dispatch (`mahcode-server`)**:
  - Updated `dispatch_external.rs` to parse model and effort specifications (`model-effort` slug or `model:effort` syntax) and dispatch to `agy --model <model> [--effort <effort>]`.
- **Official Google Antigravity SVG Icon Asset (`frontend`)**:
  - Copied official Google Antigravity vector icon (`~/Downloads/google-antigravity-icon.svg`) to `frontend/src/assets/google-antigravity-icon.svg`.
  - Updated `AntigravityIcon.tsx` to render the official high-fidelity SVG asset across all model pickers, headers, and sidebar session rows.
- **Verification**: `cargo check --workspace`, `cargo test --workspace` (445 tests passing), `cargo clippy --workspace -- -D warnings`, line caps (<1,000 lines), frontend vitest (415 passing), and live test of `antigravity/gemini-3.8-flash-high` via `send_message`.

**Previous Update (2026-11-15):** Unit 11.2 completes Antigravity integration across REST, MCP, and Web/macOS UI:
- **Model Discovery & Catalog (`mahcode-server`)**:
  - Registered Antigravity models (`antigravity/default`, `antigravity/gemini-3.8-flash`, `antigravity/gemini-4-argon`, `antigravity/claude-sonnet-5-5`) in `GET /api/models` (`routes.rs`) and `get_models` MCP tool (`mcp_tools.rs`).
  - Allows UI selectors and picker popovers to filter and match models when typing "ant" with full metadata (context window, provider, model ID).
  - Updated `routes_tests.rs` to verify that when no third-party API providers are configured, external Antigravity models are correctly exposed.
- **Frontend & App Bundling (`frontend` & `macos`)**:
  - Connected `AntigravityIcon` in `ModelPicker.tsx` (trigger button and option rows with provider badge).
  - Wired `AntigravityIcon` in `SessionRow.tsx` (sidebar session list) and `SessionHeader.tsx` (session top bar) when `session.agent`, `session.selected_model`, or `session.title` includes "antigravity".
  - Rebuilt web assets and re-installed `/Applications/mahcode.app` via `./scripts/macos-app.sh --install`.
- **Live Self-Test via MCP**:
  - Dispatched test prompt to Antigravity session (`f27d5a39-cd4e-4beb-8848-35b3827f19b5`) via `local-mahcode` MCP `send_message`.
  - Verified live streaming execution through external `agy` process, prompt persistence, and assistant message completion.
- **Verification**: `cargo check --workspace`, `cargo test --workspace` (442 server tests passing), `cargo clippy --workspace -- -D warnings`, line caps (<1,000 lines), and 415 frontend vitest tests passing.

**Previous Update (2026-11-15):** Unit 11.1 adds external engine execution (`agy stream-json`) and the official Antigravity rainbow gradient arch icon in Desktop and Mobile UI:
- **Server Dispatcher (`mahcode-server`)**:
  - Added `crates/mahcode-server/src/dispatch_external.rs` (+ `dispatch_external_tests.rs`) to dispatch sessions where `agent == "antigravity"` (or `agy`) directly to the external engine process.
  - Spawns `agy` in `stream-json` mode anchored to the session's canonical `workspace_root`, passing the user prompt without polluting or conflicting with mahcode's internal manager system prompts.
  - Parses incoming NDJSON streams into native `SystemEvent`s: maps `agent_response` text/thought to `SystemEvent::TokenDelta` and `SystemEvent::ThinkingDelta`, and maps `tool` events (`state: ACTIVE` / `DONE`) to `SystemEvent::ToolStarted` and `SystemEvent::ToolCompleted`.
  - Integrates cancellation via `CancellationToken` and persists the completed assistant turn into SQLite.
  - Wired into `crates/mahcode-server/src/dispatch.rs` so external engines bypass standard provider resolution and manager prompt injection.
- **Frontend Vector Badge (`frontend`)**:
  - Added `frontend/src/components/ui/AntigravityIcon.tsx` rendering the official Antigravity curved arch with its 5-stop rainbow linear gradient (`#2979FF` -> `#00E5FF` -> `#76FF03` -> `#FFD600` -> `#FF3D00`).
  - Updated `SessionRow.tsx` and `SessionHeader.tsx` to conditionally render the vector badge when `session.agent === "antigravity"`.
- **Verification**: `cargo check --workspace`, `cargo test --workspace` (442 server tests passing), `cargo clippy --workspace -- -D warnings`, line caps (<1,000 lines), and 415 frontend vitest tests passing.

**Previous Update (2026-11-15):** macOS permission + MCP auto-load fixes (uncommitted, pending user commit):
- **CLI (`mahcode-cli`)**: new `service/bundle.rs` (+ `bundle_tests.rs`). On macOS `mahcode server install|start|restart` wrap `~/.cargo/bin/mahcode` in `~/Library/Application Support/mahcode/mahcode Agent.app` (`dev.mahcode.agent`, LSUIElement/LSBackgroundOnly, usage strings, optional AppIcon.icns reused from the Mac app), signed with `MAHCODE_CODESIGN_IDENTITY` (hardened runtime, Apple Events entitlement; keychain unlocked via `kc-pass`) or ad-hoc with a warning. Re-copied/re-signed only when the source SHA-256 (recorded in Info.plist), icon, identity (stamp `mahcode Agent.signing`) or signature validity changed; swapped in by rename. launchd ProgramArguments point into the bundle; `AssociatedBundleIdentifiers` added; `server status` shows bundle + signature. `daemon.sh build` refreshes the bundle when the service is installed.
- **Server**: `McpStatusCache` read modes `Cached | Auto | Refresh`; `GET /api/sessions/{id}/mcp?auto=1` discovers only without a cache younger than `AUTO_MAX_AGE` (10 min). New `mcp_client/self_ref.rs` skips imported HTTP servers that point at this daemon's own loopback `/api/mcp` (port recorded at bind).
- **Frontend**: `useSessionMcp` loads cached then `auto` on open (shows "Checking…"), focus re-reads cache, Check now/Refresh send `refresh`.
- **Mac app**: `Keychain.swift` memoises values per launch and, after the first successful login-keychain read under a new signing fingerprint (leaf cert SHA-256 + cdhash), deletes and re-adds the item with default access so the current app is its creator (tracked in UserDefaults `keychainMigratedFor`). Swift tests cover migration.

**Previous Update (2026-11-14):** MCP status reads no longer start MCP servers (fix for repeated macOS "mahcode would like to control this Mac" prompts on every session click):
- **Root cause**: the web/Mac Overview card (and the TUI session switch) called `GET /api/sessions/{id}/mcp`, which ran `mcp_client::discover_tools` and spawned every configured stdio server (e.g. `yab-browser` imported from `~/.claude.json`) under the launchd daemon.
- **Server (`mahcode-server`)**: new `mcp_client/status_cache.rs` (`McpStatusCache`, a process-wide cache of the last discovery statuses keyed by canonical workspace path, plus `REFRESH_WINDOW` = 10 s and `NOT_STARTED`). `mcp_client::configured_statuses` parses config only, never connects, and reports enabled servers as `not started`. `list_session_mcp` returns the cached statuses by default, or config-only statuses when nothing is cached. `?refresh=1|true|yes` runs real discovery, rate-limited per workspace. `dispatch.rs` records each turn's discovery statuses in the cache. The audit found no other view-only discovery path; session turns still discover (expected).
- **Frontend**: `useSessionMcp` reads the cached statuses on session switch and focus (`reload`). `refresh` (`?refresh=1`) runs only from Overview Refresh / ⋮ → Refresh and the new "Check now" action on the MCP section. `not started` maps to a new grey `idle` kind labelled "not started".
- **Tests**: `mcp_client/status_cache_tests.rs` checks that the default read never discovers, that refresh discovers and later reads reuse the cache, the per-workspace rate limit, the window expiry, that turn-recorded statuses are served, canonical keys, and that config-only statuses never run a stdio command (marker file absent; a control run of a real connection creates it). `routes_mcp_status_tests.rs` covers the route default and the rate-limited refresh. Frontend: `overviewModel.test.ts` (idle mapping/count), `OverviewCard.test.tsx` (grey dot + Check now), `http.projects.test.ts` (refresh query only when requested).
- **Docs**: `docs/session-api.md` covers the MCP status endpoint and the `refresh` parameter.

**Latest Update (2026-11-14):** Unit 10.40 wraps MCP `tools/call` results and tool-level errors into standard `CallToolResult` structures (`content: [{"type": "text", "text": ...}]`, `isError: bool`, `structuredContent`):
- **MCP Server Protocol (`mahcode-server`)**:
  - In `crates/mahcode-server/src/mcp.rs`, wrapped all `tools/call` return values into standard `CallToolResult` envelopes with pretty-printed JSON in `content[0].text`, `isError: false`, and preserved `structuredContent` for newer MCP clients (MCP `2025-06-18`+).
  - Converted tool-level errors (missing tool arguments, invalid IDs, unknown sessions, upstream domain errors) into successful JSON-RPC results with `isError: true` and the error message in `content[0].text`, allowing LLM clients (such as Claude Code) to see error text instead of empty results.
  - Reserved JSON-RPC `-32602` error responses strictly for protocol issues: missing method, missing `name` parameter, or unknown tool name.
- **Test Suite Updates**:
  - Updated `crates/mahcode-server/src/mcp_tests.rs` to verify `structuredContent`, test protocol vs tool-level errors, and added `tools_call_conforms_to_call_tool_result_spec` and `tools_call_tool_level_error_returns_is_error_true`.
  - Updated `crates/mahcode-server/src/mcp_automation_tools_tests.rs` and `crates/mahcode-server/src/session_ttl_tests.rs` to handle wrapped tool results.
- **Verification**: `cargo check --workspace`, `cargo test --workspace` (1,700+ tests passing), `cargo clippy --workspace -- -D warnings`, and file line caps verified.

**Latest Update (2026-11-14):** The daemon now runs as a real OS background service (`mahcode server …`, also `mc server …`):
- **CLI (`mahcode-cli`)**: New `server install|uninstall|start|stop|restart|status|logs [-f] [-n N]` in `crates/mahcode-cli/src/service/` (`mod.rs`, `env_file.rs`, `sync.rs`, `launchd.rs`, `systemd.rs`, `cmd.rs`, each with a sibling `*_tests.rs`). External commands go through a `Runner` trait, so tests never call `launchctl`/`systemctl`.
- **macOS**: LaunchAgent `~/Library/LaunchAgents/dev.mahcode.daemon.plist` (`RunAtLoad`, `KeepAlive {SuccessfulExit:false}`, `ThrottleInterval 5`, `ProcessType Interactive`, `NumberOfFiles 8192`, PATH/HOME + daemon.env in `EnvironmentVariables`, log `~/.local/share/mahcode/logs/daemon.log`, which is rotated to `.1` above 10 MB on start). Uses `launchctl bootstrap/bootout/kickstart [-k]/print`, and treats an already-loaded job as success.
- **Linux**: systemd user unit `~/.config/systemd/user/mahcode.service` (`Restart=on-failure`, `EnvironmentFile=-~/.config/mahcode/daemon.env`). Without a systemd user session (containers, k8s PID 1) it prints a clear error. The container entrypoint is unchanged.
- **Environment**: new `~/.config/mahcode/daemon.env` (0600). `install` merges `MAHCODE_ALLOWED_ORIGINS`, `MAHCODE_DATA_DIR`, `MAHCODE_API_TOKEN_FILE`, `MAHCODE_TRUSTED_PROXIES`, `PORT` and `HOST`: process env first, then the existing daemon.env, then `./local.env` (with `$VAR` expansion). An invalid `HOST`/`PORT` falls through to the next source, unmanaged keys are kept, and secret-looking keys get a warning. `start`/`restart` re-render the definition from daemon.env and keep the recorded binary.
- **Binary**: `~/.cargo/bin/mahcode` is used; a `target/` build dir is never used unless `--binary` is given.
- **`mc` auto-start**: `ensure_daemon_running` starts the installed service (only when its port matches) instead of spawning a child, and falls back to spawning if the service start fails.
- **`scripts/daemon.sh`**: `start|stop|restart|status|install|uninstall|logs` now call `~/.cargo/bin/mahcode server …`. `deploy` = build + `server install` + `server restart`. The Ghostty hand-off and the perl setsid hack are gone. `build` optionally code-signs `~/.cargo/bin/mahcode` when `MAHCODE_CODESIGN_IDENTITY` is set (it unlocks the signing keychain first).
- **Docs**: README "Running the Daemon", `docs/guides/installation.md`, `docs/guides/local-config.md` (daemon.env section; the Ghostty section is replaced by "privacy prompts under launchd"), `local.env.example`, `macos/README.md`, `docs/guides/relay.md`.
- **Verification**: `cargo check --workspace`, `cargo test --workspace` (1,709 passed), `cargo clippy --workspace -- -D warnings`, and line caps all pass. Live switch-over on macOS: the service is healthy, CORS for `mahcode-app://app` works, the relay is online, launchd restarted the daemon after `kill -9`, `server stop` was not restarted, and `mc` auto-started the stopped service.

**Latest Update (2026-11-10):** Unit 10.39 enables `DonSeTch` web search tools for token-authenticated remote daemons and fixes remote TUI session switching / reconnect subscriptions:
- **Authenticated Remote WebProvider (`mahcode-server`)**: Added `web_tools_enabled(host, api_token)` in `crates/mahcode-server/src/daemon.rs` so `WebProvider::start_background` is enabled both on loopback binds and on non-loopback binds (`0.0.0.0`) protected by `MAHCODE_API_TOKEN`.
- **Container Runtime & Pre-staged DonSeTch (`Dockerfile`)**: Switched container build/runtime stages from `alpine:3.20` (`musl`) to `rust:1-bookworm` / `debian:bookworm-slim` (`glibc` + `libstdc++6` + `libgcc-s1`) and pre-installed SHA-256 verified `DonSeTch v4.10.3` so `donsetch mcp` starts immediately inside Kubernetes pods.
- **WebSocket Reconnect Session Tracking & Stale `Subscribed` Guard (`mahcode-tui`, `mahcode-cli`)**:
  - Updated `TuiWsClient` (`crates/mahcode-tui/src/client.rs`) to track `current_session_id` across `Subscribe`, `SendMessage`, and `SendMessages` commands so WebSocket reconnects re-subscribe to the user's current session rather than reverting to the initial startup `config.session_id`.
  - Guarded `WsServerMessage::Subscribed` in `crates/mahcode-tui/src/app_events.rs` so stale subscription acknowledgements never overwrite an already-selected `active_session_id`.
  - Updated `resolve_or_create_project_for_dir` (`crates/mahcode-cli/src/project_session.rs`) to avoid local filesystem canonicalization mismatches on remote paths, and updated `complete_session_delete` (`crates/mahcode-tui/src/app_sessions_sidebar.rs`) to set `pending_session_create = true` when the last session in a project is deleted.
- **Verification**: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, and file line caps (< 1,000 lines across all crates) verified.

**Latest Update (2026-11-08):** Unit 10.38 renders compact MCP server rows and wraps overflowing names in the telemetry side panel:
- **Compact Tool Count Format**: Replaced verbose `connected; discovered N tools` with compact `(N tools)` / `(1 tool)` in `mahcode-tui::telemetry`, letting the green status dot convey connectivity without text noise.
- **Overflow Wrapping**: Replaced the fixed 16-character column truncation/collision with width-aware rendering. If a long server name like `opencode-browser-plugin` exceeds available width when paired with its tool count, the status wraps gracefully to the next line indented by two spaces, eliminating text clipping or fused strings. Long blocked/unavailable error messages wrap cleanly within drawer bounds.
- **Verification**: `cargo check --workspace`, `cargo test --workspace` (1,000+ tests passing), `cargo clippy --workspace -- -D warnings`, and file line caps verified.

**Latest Update (2026-11-07):** Unit 10.37 injects runtime workspace environment context (project directory & current date) into system prompts:
- **Environment Injection**: Added `mahcode_agent::system_prompts::environment_context` formatting `Project directory: <path>` and `Today's date: <D Mon YYYY>`.
- **Manager & Subagent Coverage**: Injected environment context into root turn dispatch (`dispatch.rs`) and subagent prompts (`subagent_session_prompt`), ensuring LLMs always know their active project directory and real-world local date without hallucinating temporal context.
- **Verification**: `cargo check --workspace`, `cargo test --workspace` (1,000+ tests passing), `cargo clippy --workspace -- -D warnings`, and file line caps verified.

**Latest Update (2026-11-07):** Unit 10.36 fixes MCP discovery and tool naming:
- **Project Discovery (`.mc/mcp.json`)**: Added `.mc/mcp.json` and `.mc/mcp.jsonc` as native, first-class project-level MCP configurations with `"mahcode project"` source origin, evaluated before vendor fallbacks.
- **Unmangled & Unprefixed Tool Identifiers**:
  - Removed internal source family prefixes (`claude__`, `codex__`, `opencode__`) so exposed MCP tools are cleanly named `mcp__{server}__{tool}` (e.g. `mcp__okxbox__okx_stage_trade_intent`).
  - Preserved ASCII alphanumeric characters, underscores (`_`), and hyphens (`-`) in `tool_name_segment` to avoid unnecessary hex escaping (such as `_5f` for `_` or `_2d` for `-`).
- **Global & Precedence Preservation**: Continued full support for global Codex, OpenCode, and Claude configurations while preventing naming collisions across servers.
- **Verification**: `cargo check --workspace`, `cargo test --workspace` (1,000+ tests passing), `cargo clippy --workspace -- -D warnings`, and file line caps verified.

**Latest Update (2026-11-07):** Unit 10.35 automates and documents local daemon + TUI deployment with customizable command aliases:
- Created `./deploy.sh` and `./scripts/deploy.sh` turnkey installer script supporting custom shortcut alias names (`mc`, `mac`, `mahc`, `none`) and custom install directories (auto-detecting `~/.local/bin` and `~/.bin` in `$PATH`).
- Enhanced `./scripts/daemon.sh` with parameter and environment-variable support (`ALIAS_NAME`, `BIN_DIR`) for `build` and `deploy` commands, including PATH validation and friendly hints.
- Added comprehensive deployment guide in [`docs/guides/installation.md`](docs/guides/installation.md) covering background daemon lifecycle, TUI launch options, and alias customization.
- Updated [`README.md`](README.md) Quick Start & Installation sections.

**Latest Update (2026-11-07):** Unit 10.34 fixes automatic compaction visual summary rendering and delivers non-blocking event-driven waiting mechanisms (`wait_for_session` / `wait_idle`):
- **Automatic Compaction Visual Summary Fix**:
  - In `crates/mahcode-cli/src/transcript_hydration.rs`: When hydrating system `<conversation-checkpoint>` records (in both main transcript and child views), if not preceded by an explicit visual assistant card, automatically hydrate a synthetic `TranscriptItem::Assistant` with the clean summary.
  - In `checkpoint_divider_positions`: Enclose the synthesized summary card with `--- Compaction Started ---` and `--- Compaction Completed ---` dividers so summary text always renders cleanly between them rather than showing stacked empty dividers.
  - In `crates/mahcode-agent/src/runner_compaction.rs`: Persist a visual `Role::Assistant` summary message alongside the `<conversation-checkpoint>` anchor on automatic compaction, matching manual `/compact` behavior.
  - In `crates/mahcode-core/src/event.rs` & `mahcode-tui`: Extended `SystemEvent::CompactionCompleted` to carry `summary: Option<String>` so live auto-compaction displays the synthesized summary in the TUI without awaiting a full refresh.
- **Event-Driven Session Waiting (`wait_for_session` / `wait_idle`)**:
  - In `crates/mahcode-server/src/mcp_tools.rs`: Added `wait_for_session` and `wait_idle` MCP tools that subscribe to `state.event_bus` and wake up instantly when the session completes, halts for a question, or faults, returning the final status, processing flag, question object, subagent counts, and latest assistant response without tight client polling.
  - Extended `send_message` with `wait: true` to use non-blocking event-bus waiting.
  - Supported `timeout_seconds` (up to 600s / 10 minutes) and `timeout_ms` across both MCP tools and REST endpoints (`/api/v1/sessions/{id}/wait` and `/api/v1/sessions/{id}/wait_idle`).
- **Verification**: `cargo check --workspace`, `cargo test --workspace` (1,000+ tests passing), `cargo clippy --workspace -- -D warnings`, and file line cap audit pass cleanly.

**Latest Update (2026-11-07):** Unit 10.33 delivers first-class inbound MCP server capabilities for agent-to-agent interactions:
- Added comprehensive native MCP tools in `mahcode-server/src/mcp_tools.rs`:
  - `search_sessions`: Multi-condition search (fuzzy query across titles/session IDs/paths, directory scope, status filter, ascending/descending ordering on created_at/updated_at/title, and pagination).
  - `get_session_logs`: Paginated message, thinking trace, and tool call inspection.
  - `create_session`: Creates a new session in any workspace directory.
  - `send_message`: Submits user messages, optionally long-polling for turn completion.
  - `get_session_status`: Real-time status reporting, subagent tree details, and latest result summary.
  - `get_models`: Lists all configured and discovered models with their provider IDs and token limits.
  - `register_model`: Programmatically registers models and provider gateways directly into `~/.config/mahcode/config.toml` without manual file editing, triggering immediate catalog refresh.
- Added `mahcode mcp serve` CLI subcommand to proxy JSON-RPC 2.0 over standard input/output (stdio) directly to the daemon.
- Updated documentation in `docs/mcp-interoperability.md` and `README.md`.
- All workspace gates pass: `cargo check`, `cargo test` (1,300+ tests), `cargo clippy -D warnings`, and file line caps verified.

**Latest Update (2026-11-07):** Unit 10.32 updates the model refresh command and retires legacy CLI-proxy branding:
- Replaced `/refresh-cli-providers` with `/refresh-models` (aliases `/refresh-providers`), updating the autocomplete catalog, help text, and documentation.
- Streamlined transcript status notices to "Refreshing model providers..." and "Refreshed N models." without legacy CLI-proxy references.
- Verified all workspace unit and integration tests pass cleanly with zero warnings (`cargo test --workspace`, `cargo clippy --workspace -- -D warnings`).

**Latest Update (2026-11-07):** Unit 10.31 fixes four backlog issues across composer badge handling, destructive keybindings, `/new` session selection, and Option+Backspace word deletion:
1. **BUG-001**: Added surrounding space padding when badges (image or compact text) are inserted in the composer (`insert_paste`), preventing immediately-typed text from fusing into the badge token. Extended `extract_existing_image_files` and `find_image_files_in_text` to detect valid image paths even when directly enclosed in brackets or adjacent to text without spaces.
2. **BUG-002**: Removed plain Backspace / Delete session deletion triggers from the empty chat composer. Session deletion is now strictly bound to the `/delete-session` command or explicit session list deletion keys, preventing accidental chat deletion.
3. **BUG-003**: Updated `handlers.rs` on session creation so that `sidebar_selected_session` is immediately updated along with `active_session_id`, ensuring `/new` sessions are properly selected and highlighted when created.
4. **BUG-004**: Redefined `delete_word_left` (Option+Backspace / Alt+Backspace) in `InputState` to delete all characters back to the preceding whitespace boundary, ignoring punctuation so words like `foo,bar` delete in a single press.
Verification: `cargo check --workspace`, `cargo test --workspace` (550+ tests passing), `cargo clippy --workspace -- -D warnings`, and `./scripts/daemon.sh build` pass cleanly. Rust line counts remain strictly under 1,000 lines.

**Latest Update (2026-11-05):** Unit 10.30 fixes three TUI/runtime defects. Compaction now emits explicit `--- Compaction Started ---` and `--- Compaction Completed ---` transcript dividers for manual and automatic compaction. The TUI reconstructs these transcript-only markers from persisted checkpoint rows on cold parent and child history hydration, keeps their indexes stable across repeated compaction and history refresh, and preserves active streaming rows when inserting them; the markers never enter provider messages. Glob searches now include files under the workspace `.mc` directory even when hidden or ignored, while retaining the normal hidden and ignore filters elsewhere and honoring explicit path scopes. Investigated the `Local TypeScript Code Review` session in `/Users/nc/work/testproject`: the last provider-reported input count was 29,320 before two large HTML reads totaling about 83 KB, and automatic compaction began immediately afterward. The compactor estimates the assembled request at roughly one token per four characters and triggers above `context_limit`, so the evidence points to the displayed provider count lagging accumulated tool output; the database does not preserve the exact pre-compaction estimate. Verification: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, focused compaction/glob tests, formatting checks, `git diff --check`, and the Rust line-cap scan pass.

**Latest Update (2026-11-04):** Unit 10.25 adds project-scoped `.mc/watchdog.md` with optional periodic `frequency`, bounded recent-message context, optional model override, and a built-in policy fallback. The server runs distinct `watching` and `reacting_to_stop` evaluations, strips stored thinking from bounded transcript snapshots, and exposes watchdog-only `send_message` (deferred), `steer_message` (interrupting), `stop_session`, and safe-boundary `compact` actions. Durable manual-stop suppression prevents watchdog and late-child resumption until a new user message; stop handoff and action processing are included in `/wait`. The TUI shows Watchdog status on subscribe and in the header, and reloads watchdog-attributed notes. Retired the Overseer runtime, prompts, REST/MCP history surfaces, and TUI event presentation while retaining legacy database rows and cleaning old sidecars on session deletion. `.mc/compact.md` remains independent; frontend untouched. Adjusted provider discovery coverage to permit unknown context-window metadata while checking known static entries. Verification: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, `git diff --check`, and the Rust line-cap scan pass.
- Phase 0: Ground Rules & Architecture (100%)
- Phase 1: Workspace & Core Contracts (`mahcode-core`) (100%)
- Phase 2: OpenCode Tooling Suite (`mahcode-tools`) (100%)
- Phase 3: Provider Client & Streaming (`mahcode-provider`) (100%)
- Phase 4: Session Runner & Subagents (`mahcode-agent`) (100%)
- Phase 5: Daemon Server & API (`mahcode-server`) (100%)
- Phase 6: High-Fidelity Web UI (`frontend/`) (100%)
- Phase 7: Terminal TUI Client (`mahcode-tui`) (100%)
- Phase 8: CLI Integration, Daemon Auto-Spawn & Packaging (`mahcode-cli`) (100%)
- Phase 9: TUI OpenCode Polish & End-to-End Live Harness (100%)
- Phase 10: Live Testing Defects & Context Limit Auto-Detection (100%)

Latest Update (2026-11-03): Unit 10.18 delivered. Delivered instant steering preemption, enhanced terminal keyboard disambiguation for Cmd+Backspace, and aligned the manager orchestration prompt. In `mahcode-agent/src/runner.rs`, implemented tool preemption: if a steer arrives while an assistant step produces tool calls, tool execution is completely skipped or in-flight tool tasks are cancelled (`execute_tool_calls_tracked`), recording clean error tool results with `"tool execution skipped due to user steering"` or `"interrupted by user steering"` to preserve OpenAI/Anthropic tool protocol integrity while immediately proceeding to the steered step without 50+ second latency. In `mahcode-agent/src/system_prompts.rs`, replaced the negative `- Never call spawn_agent / subagent...` constraint with explicit Orchestration & Delegation instructions aligned with `AGENTS.md`. In `mahcode-tui/src/terminal.rs`, enabled `PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)` on construction and popped on restore, enabling macOS terminals (Ghostty, Kitty, Wezterm, iTerm2) to disambiguate `Cmd+Backspace` (`KeyModifiers::SUPER`), while adding `KeyModifiers::ALT` fallback to `app_sessions_sidebar.rs` for terminals mapping Option+Backspace. Added unit tests in `runner_steer_tests.rs` (204 lines) and `system_prompts_tests.rs`. `cargo check --workspace`, `cargo test --workspace` (1,300+ tests), and `cargo clippy --workspace --all-targets -- -D warnings` pass cleanly with zero warnings; all Rust source files remain strictly below 1,000 lines.

Latest Update (2026-11-03): Retired Overseer controls and run-history presentation from `mahcode-tui`, including `/overseer`, its modal, telemetry section, history drawer, and branded transcript item. Removed the Overseer compact recipe template and prompt; compact recipe scaffolding is rejected, and existing `.mahcode/overseer/compact.md` files are ignored without modification. Preserved independent `/compact`, generic watcher/onstop engine behavior, serialized events, persistence, REST/MCP history APIs, and frontend files. Updated current planning docs to separate future `.mc/compact.md` policy from legacy Overseer recipes. Verification: `cargo check --workspace`, `cargo test --workspace` (1,371 passed across 16 suites), `cargo clippy --workspace -- -D warnings`, `git diff --check`, and Rust line-cap checks for changed agent/TUI files passed. The whole-repository formatter check reports pre-existing formatting differences; a repository-wide line-count scan also finds the existing `crates/mahcode-server/src/dispatch.rs` at 1,002 lines (no changed file exceeds 1,000 lines).

Latest Update (2026-11-02): The reported background inspection failure was traced to a model-generated ID combining portions of the real child and parent IDs. Child-control tool descriptions now require the complete exact ID, and unavailable-ID errors provide up to ten authorized child IDs and direct the manager to `child_sessions` for the full list. Manager instructions now say to acknowledge a background delegation, wait without polling or duplicating its work, and handle user-requested inspection or control while it runs. Persisted child completion reports now trigger an idle parent reaction, with durable reaction tracking and dispatch serialized against other parent turns. A crash during reaction can cause a retry, so reaction delivery is at least once rather than exactly once. Controls retain live child state across parent turns and TUI reconnects during the daemon lifetime; child control handles are not restored after a daemon restart. `cargo check --workspace` and `cargo clippy --workspace -- -D warnings` pass. No tests were run for this update.

Latest Update (2026-11-02): Agent profile `mode` now supplies the spawn mode when the manager omits a mode argument. Explicit spawn mode still overrides the profile, and profiles without a mode retain foreground behavior. This fixes profiles declaring `mode: background` being silently forced into foreground by the tool schema default. `cargo check --workspace` and `cargo clippy --workspace -- -D warnings` pass; tests were not run.

Latest Update (2026-11-02): Agent search now matches multi-word queries term by term across profile names and descriptions, so queries such as `typescript reviewer code review` can find `typescript-reviewer`. Investigation of the TypeScript review session found that its complete 9,214-character child report was stored, but the automatically delivered background completion summary was clipped at 4,000 characters without a marker. The manager then requested 50 transcript messages, which diluted the inspection output budget. Completion summaries now preserve up to 32,768 characters and explicitly mark longer output; manager instructions say to wait for the automatic result and inspect only when asked or when truncation is marked. Focused `limit: 1` inspection can use most of the existing 64 KiB output budget while retaining visible tool-call metadata where possible, with tool guidance to retry a truncated result narrowly and never resume a completed child just to retrieve output. `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, Rust line-count checks, targeted rustfmt checks and `git diff --check` pass.

Latest Update (2026-11-02): Unit 10.17 delivered. Fixed TUI freezing, slow typing, and buffered unfreeze burst during streaming execution. Added `TuiWsClient::try_next` to batch-drain all in-flight WebSocket chunks before triggering a redraw. In `mahcode-cli/src/handlers.rs`, added `biased;` to `tokio::select!` and prioritized terminal user events (`events.next()`) as the first branch with immediate forced redraws (`force_draw = true`), ensuring keystrokes, scrolling, and clicks are never starved or delayed during high-throughput token floods. Throttled periodic streaming redraws to ~30 FPS (`MIN_STREAM_FRAME_INTERVAL = 30ms`), eliminating PTY stdout buffer saturation and blocking `libc::write` in crossterm `stdout.flush()`. Extracted `session_server_message.rs` (79 lines) to maintain modular file boundaries under 1,000 lines. Added unit and regression tests in `client_tests.rs` and `handlers_throttle_tests.rs`. `cargo check --workspace`, `cargo test --workspace` (529+ tests, full workspace green), and `cargo clippy --workspace --all-targets -- -D warnings` pass cleanly with zero warnings; all Rust source files remain strictly below 1,000 lines.

Latest Update (2026-11-02): Unit 10.16 delivered. Fixed empty-composer `Cmd+Backspace` session deletion, restored idle cursor blinking animation in TUI, and resolved race condition in CLI stream provider stderr drain. In `mahcode-tui/src/app_sessions_sidebar.rs`, lifted the `app.sidebar_visible && area_is_visible` requirement so pressing `Cmd+Backspace` (`KeyModifiers::SUPER`), `Ctrl+Backspace` (`KeyModifiers::CONTROL`), `Ctrl+U`, or `Ctrl+H` when the composer input is empty immediately triggers the session delete confirmation modal even when the sessions sidebar is closed. In `mahcode-cli/src/handlers.rs`, restored smooth ~2 Hz caret blinking across composer and modal search bars during idle states by dirtying the render loop when `tick % 15 == 0`. In `mahcode-provider/src/cli_stream_provider.rs`, tracked the child process stderr reader `JoinHandle` and awaited it upon child exit before inspecting `captured_stderr.lock()`, ensuring error diagnostics reliably capture complete stderr output. Added unit tests in `app_sessions_sidebar_tests.rs`, `handlers_tests.rs`, and `config_tests.rs`. `cargo check --workspace`, `cargo test --workspace` (524+ tests in tui/cli, full workspace green), and `cargo clippy --workspace --all-targets -- -D warnings` pass cleanly with zero warnings; all Rust source files remain strictly below 1,000 lines.

Latest Update (2026-11-02): Unit 10.15 delivered. Fixed multi-step thinking block aggregation and tool-call streaming for CLI providers. In `mahcode-tui/src/app_events.rs`, `ThinkingDelta` and `TokenDelta` now detect when a prior step has already produced visible text content or tool executions, splitting into a fresh `TranscriptItem::Assistant` card (`App::split_pending_step`) rather than merging subsequent thoughts into the completed block above. In `mahcode-provider/src/opencode_free.rs`, added `"tool_use"` and `"tool_call"` NDJSON stdout parsing to `StreamChunk::ToolCall(ToolCallDelta)`, while keeping prompt compilation clean and unpolluted without injecting artificial preamble directives. Added unit tests in `opencode_free_tests.rs` and `app_step_splitting_tests.rs`. `cargo check --workspace`, `cargo test --workspace` (1,300+ tests), and `cargo clippy --workspace --all-targets -- -D warnings` pass cleanly with zero warnings; all Rust source files remain strictly below 1,000 lines.

Latest Update (2026-11-02): Unit 10.14 delivered. Resolved session deletion keybindings, question modal layout alignment, and `/new` session project scoping. Plain Backspace or Delete no longer triggers delete confirmation in chat or the session sidebar list; requires `Cmd+Backspace` (`KeyModifiers::SUPER`) or `Ctrl+Backspace` (`KeyModifiers::CONTROL`), and footer hint was updated to `"cmd+bksp: delete selected"`. Bottom-sheet modals (`TuiModal::Question` and `TuiModal::Permission`) are now strictly scoped to `chat_area` (`areas.input.x`, `areas.transcript.y`, `areas.input.width`, `areas.status.y - areas.transcript.y`) rather than spanning from terminal column 0 across the sidebar, ensuring the cyan rail and question text align with chat text margins and leave the sidebar unobstructed. The `/new` slash command and session creation in `mahcode-cli` now resolves and creates projects matching the active/selected session directory or `app.cwd` (`create_session_for_project_dir`), rather than always defaulting to `std::env::current_dir()`. `cargo check --workspace`, `cargo test --workspace` (1,300+ tests), and `cargo clippy --workspace --all-targets -- -D warnings` pass cleanly with zero warnings; all Rust source files remain strictly below 1,000 lines.

Latest Update (2026-11-02): Unit 10.13 delivered. Fixed startup latency and session display delay in `mc` / `mahcode tui`. Offloaded external MCP server discovery (`/api/sessions/{id}/mcp`, taking ~1.9s) to a background task via the `mcp_tx` channel. Removed premature empty frame draw; lightweight session metadata (`sessions`, `models`, `session_record`, `messages`, `skills`, taking ~3ms total) is fetched and hydrated before the initial draw so the very first rendered frame instantly displays all sessions, title, active model, and conversation transcript with zero lag or pop-in. `cargo check --workspace`, `cargo test --workspace` (1,300+ tests), and `cargo clippy --workspace --all-targets -- -D warnings` pass cleanly with zero warnings; all Rust source files remain strictly below 1,000 lines.

Latest Update (2026-11-02): Unit 10.12 delivered. Fixed TUI scrolling latency and responsiveness by filtering unneeded `MouseEventKind::Moved` events in `event.rs`, coalescing rapid mouse/trackpad bursts, and transitioning the render loop in `handlers.rs` to on-demand dirty rendering (redrawing only on input/messages/active animations rather than burning 30 FPS redraws when idle). Implemented persistent model catalog caching on disk (`~/.local/share/mahcode/model_catalog_cache.json`) for instant 0ms startup and offline availability. Added hourly background auto-refresh in `mahcode-server` daemon, and wired the `/refresh-cli-providers` slash command (with `/refresh-models` and `/refresh-providers` aliases) to trigger immediate refresh of Antigravity and OpenCode CLI models. `cargo check --workspace`, `cargo test --workspace` (1,300+ tests), and `cargo clippy --workspace --all-targets -- -D warnings` pass cleanly with zero warnings; all Rust source files remain strictly below 1,000 lines.

Latest Update (2026-11-02): Unit 10.11 delivered. Fixed pasted absolute file paths (e.g. `/Users/nc/...`) being misinterpreted as unknown slash commands by validating that command triggers must be single valid keyword identifiers (`[a-zA-Z0-9_-]+` without `/` or `\`). Refactored subagent event routing out of `app_modal.rs` into sibling module `app_modal_subagent.rs`, reducing `app_modal.rs` to 801 lines. Added accurate context window sizes for OpenCode Free models (`deepseek-v4.1-flash-free` -> 200k, `big-pickle` -> 200k, `glm-5.3-flash-free` -> 200k, `mimo-v2.6-flash-free` -> 200k, `flint-40b-free` -> 256k, `beam-free` -> 1M, `nemotron-3.5-super-vl-free` -> 1M) and Antigravity models (`claude-*` -> 200k, `gpt-oss-120b` -> 128k, `gemini-*` -> 1M). Added unit tests in `app_commands_tests.rs`, `opencode_free_tests.rs`, and `antigravity_tests.rs`. `cargo check --workspace`, `cargo test --workspace` (1,300+ tests), and `cargo clippy --workspace --all-targets -- -D warnings` pass cleanly with zero warnings; all Rust source files remain strictly below 1,000 lines.

Latest Update (2026-11-02): Unit 10.10 delivered. Optimized startup latency and eliminated black screen in `mc` / `mahcode tui` and `mahcode run`. Daemon immediately pre-populates in-memory catalogs with known static models (0ms), offloading dynamic `agy models` and `opencode models` subprocess discovery to a detached background task. TUI offloads model catalog refresh to a background worker, draws the initial frame immediately upon switching to alternate screen (eliminating black screen), and parallelizes all startup metadata fetches (`skills`, `mcp`, `sessions`, `models`, `session_record`, `messages`) using `tokio::join!`. `cargo check --workspace`, `cargo test --workspace` (1,300+ tests), and `cargo clippy --workspace --all-targets -- -D warnings` pass cleanly with zero warnings; all Rust source files remain strictly below 1,000 lines.

Latest Update (2026-11-02): Unit 10.9 delivered. Implemented `OpencodeFreeAdapter` and `OpencodeFreeProvider` using the generic `CliStreamProvider` subprocess streaming abstraction in `mahcode-provider`. Free OpenCode models (`opencode/*`, e.g. `big-pickle`, `deepseek-v4.1-flash-free`, `beam-free`) now execute locally through the `opencode` CLI (`opencode run --format json --thinking --auto`) via piped stdin and parsed NDJSON stdout (streaming reasoning into `StreamChunk::Thinking` and text into `StreamChunk::Content`), resolving HTTP 403 authorization failures on the public endpoint. `opencode-go/*` models remain untouched and continue routing through the standard OpenAI HTTP provider. Model refresh discovers both Antigravity and OpenCode free models. `cargo check --workspace`, `cargo test --workspace` (1,300+ tests), and `cargo clippy --workspace --all-targets -- -D warnings` pass cleanly with zero warnings; all Rust source files remain strictly below 1,000 lines.

Latest Update (2026-11-02): Unit 10.8 delivered. Built generic CLI/subprocess streaming provider abstraction (`CliStreamProvider<A: CliStreamAdapter>`) in `mahcode-provider` with asynchronous stdin piping, line-by-line stdout framing into `StreamChunk` events, stderr buffering, non-zero exit diagnostics, and cancellation safety (`kill_on_drop(true)`). Implemented `AntigravityAdapter` / `AntigravityProvider` connecting to local `agy` via `--input-format stream-json --output-format stream-json --dangerously-skip-permissions` against user weekly subscription quota. Wired `antigravity/*` model routing in `mahcode-server` dispatch and added automatic `agy models` discovery. `cargo check --workspace`, `cargo test --workspace` (1,300+ tests), and `cargo clippy --workspace --all-targets -- -D warnings` pass with zero warnings; all Rust source files remain strictly below 1,000 lines.

Latest Update (2026-11-02): Unit 10.7 delivered. Turn cancellation and steering were stabilized: `Esc` immediately aborts active tool executions via cancellation tokens rather than running indefinitely; sequential runner loops check cancellation before dispatch; queue and steering buffers are flushed on `Esc` so rejected steers do not respawn as zombie turns; server transitions cancelled turns to Idle with synthesized closed tool cards. Dynamic MCP server listing replaces hardcoded telemetry sidebar rows: added `GET /api/sessions/{session_id}/mcp` in `mahcode-server`, querying workspace MCP servers and rendering active (green), blocked (yellow), or disabled (gray) statuses in the TUI sidebar. `cargo check --workspace`, `cargo test --workspace` (1,296+ tests), and `cargo clippy --workspace --all-targets -- -D warnings` pass cleanly with zero warnings; all Rust source files remain strictly below 1,000 lines.

Latest Update (2026-11-01): Reopening an active session now restores persisted parent history even while children run; completed parent steps are persisted during the turn. Session history reconciliation preserves live rows and steering, rejects stale/out-of-order snapshots, and validates parent status across history reads. A lifecycle-only status timestamp is added through a backward-compatible database migration. The last viewed parent session is remembered per project and revealed in the Sessions sidebar; new input during a running turn steers at the next safe boundary, with rejected steers retained. Regression coverage includes active-child history, status/read races, startup selection, sidebar visibility and steering. `cargo check --workspace`, `cargo test --workspace` (1,288 tests), and `cargo clippy --workspace -- -D warnings` pass; changed Rust files pass rustfmt, `git diff --check` passes, and Rust files remain at or below 1,000 lines. Content streamed before reconnect during an unfinished individual response becomes complete when that response finishes and history is reconciled.

Latest Update (2026-11-01): The project UI geometry reviewer now uses `gpt-6.1-terra` with high reasoning effort. Workspace verification exposed a session timestamp precision regression: creation was stored in microseconds while updates were truncated to milliseconds. Session update timestamps now use microseconds across normal, child, and recovery paths, with a deterministic regression test. `cargo check --workspace`, `cargo test --workspace` (1,263 tests), and `cargo clippy --workspace -- -D warnings` pass; changed Rust files pass rustfmt, `git diff --check` passes, and all Rust files remain at or below 1,000 lines.

Latest Update (2026-11-01): Restored subagent cards without a persisted spawn row are inserted into the parent transcript by child creation time instead of always being appended after later replies. Session creation timestamps now retain microsecond precision in every insert path; legacy whole-second child rows are placed after visible rows from that second. Session history hydration maps visible message rows to timestamps, and indexed transcript insertion keeps queued messages last. Added precise and legacy same-second regressions, a session-switch ordering regression, and indexed-insertion coverage. Final workspace verification: `cargo check --workspace`, `cargo test --workspace` (1,262 tests), and `cargo clippy --workspace -- -D warnings` pass; changed Rust files pass `rustfmt --check`, `git diff --check` passes, and all Rust files remain at or below 1,000 lines. Ordering still uses timestamps because child records do not persist an exact parent message/call anchor; ties are placed at the nearest transcript row boundary.

Latest Update (2026-11-01): Session navigation now preserves each recently active live parent view (pending assistant turn, tool cards, run state, usage, retry state, and child panels) so switching away and back does not erase an in-flight transcript. Session-view revisions reject stale A→B→A history responses. Foreground child sessions are persisted before spawn events, their transcript and final status are saved without creating a duplicate background inbox report, and child records are restored on session load/reconnect so WebSocket descendant routing resumes. Child summaries restore drawer entries and update identifiable transcript cards; terminal parent history clears stale pending/running state after returning. Added regression coverage across the agent, server, CLI, and TUI. A cold rebuild with multiple indistinguishable foreground calls to the same profile and no `display_name` still lacks a durable call-ID link; ordinary live session switching retains the in-memory association.

Latest Update (2026-11-01): Manager child-session controls now list descendants, inspect the latest N messages, queue safe-boundary steering, interrupt and inject, cancel, and resume the same child session. Incremental child snapshots repair partial tool-call rows when results arrive; microsecond timestamps keep injected messages, child output, and delivered completion reports in transcript order. Catalog restoration binds only uniquely matching spawn cards and keeps orphan cards separate, preserving launch chronology across session switches. Completed children release their runner and monitor while remaining inspectable during the daemon lifetime. Inspection responses report omitted content explicitly and remain capped at 64 KiB; MCP HTTP catalogs and stdio lines are bounded. Workspace verification: `cargo check --workspace`, `cargo test --workspace` (1,258 tests), and `cargo clippy --workspace -- -D warnings` pass; changed Rust files pass targeted rustfmt, `git diff --check` passes, and all Rust files remain at or below 1,000 lines. Production Overseer wiring and child inspection after daemon restart remain future work; the shared control-tool factory is reusable, and current controls require the live registry.

Latest Unit 10.6 verification: `cargo check --workspace`, `cargo test --workspace` (1,166 tests), and required `cargo clippy --workspace -- -D warnings` pass. Changed Rust files pass targeted rustfmt checks; `git diff --check` passes; all Rust files remain at or below 1,000 lines. An additional `cargo clippy --workspace --all-targets -- -D warnings` run reported two existing `collapsible_str_replace` findings in untouched `crates/mahcode-tui/src/markdown_tests.rs` lines 470 and 526; the new agent-test lint caught by that extra run was fixed, and the agent all-target Clippy check passes.

Latest Update (2026-10-31): TUI interaction and rendering regressions were fixed: plain `c` types normally while copy remains on explicit shortcuts; session deletion works from the intended focus; shell/control output no longer leaks command fragments; sidebar footer hints and click bounds fit short viewports; transcript wrapping accounts for badge width and grapheme cell widths; markdown tables fall back to wrapped key/value rows when a bordered table cannot fit. Running subagents now use a named, animated custom transcript card and recover known state when navigating between sessions. A new project UI geometry reviewer profile uses GPT-6.1 Sol at high reasoning effort to inspect alignment, visual fidelity, padding, clipping, and narrow render cases. Its independent final review found no actionable geometry issues. After a cold restart, an unfinished child without a persisted completion report is shown as neutral/unknown because child sessions are not yet persisted. `cargo check --workspace`, `cargo test --workspace`, and `cargo clippy --workspace -- -D warnings` pass; targeted rustfmt, diff checks, and the Rust file-size audit also pass.

Latest Update (2026-10-30): Grep/read tool output is bounded and paged: grep returns at most 100 results by default (caller cap 500), clips long match lines, caps output at 50 KiB, and reports omissions; read streams line pages capped at 2,000 lines, 2,000 characters per line, and 50 KiB with a continuation offset. Copied provider history bounds retained tool outputs to 32 KiB per result and 256 KiB total without changing the visible/persisted transcript. The context guard now counts thinking, tool schemas, and serialized tool fields in its character-based estimate. Sidebar and telemetry usage no longer present cumulative API tokens as context-window occupancy; provider-reported usage and spend remain cumulative across compaction checkpoints, whose synthetic size estimates are excluded. Regression coverage was added for long lines, output caps, pagination, bounded history, and compaction accounting. `cargo check --workspace`, `cargo test --workspace`, and `cargo clippy --workspace --all-targets -- -D warnings` pass. Full workspace rustfmt check still reports pre-existing formatting differences; every other changed Rust file passes targeted rustfmt checks, while the legacy event loop in `handlers.rs` is left as-is to avoid unrelated formatting churn. All Rust files remain below 1,000 lines.

Latest Update (2026-10-30): Provider streams now time out after 60 seconds without opening or yielding an event, allowing stalled connections to enter the configured retry path. Retry countdowns are transient orange transcript items at the end of the conversation; they update while waiting and are removed when the provider resumes. Question modals now navigate to the custom-answer row, focus it while typing, show a roughly 2 Hz blinking caret at the cursor, and align with the transcript margins. Regression coverage was added. OpenCode's current inference documentation states that free-tier chat models return HTTP 403 to clients outside OpenCode, so retries cannot make those models work through Mahcode.

**Latest Update (2026-11-04):** Unit 10.24 delivered research-grounded authoring workflows for the bundled `skill-authoring` and `agent-authoring` resources. They now require understanding the user's goal and constraints, researching until important subtopics/workflows/risks are covered, studying source context instead of snippets, preferring primary and current authoritative sources, cross-checking core claims, handling conflicts or unavailable evidence explicitly, and reviewing the finished artifact against both research and user intent. For external/current research, the guides direct Mahcode agents to use `web_search` followed by `web_fetch`, and bounded `web_crawl` when useful; local or supplied material does not force web use. Agent guidance also covers explicit tool allowlists and unavailable web tools. Existing harness-specific formats and the rule separating agent creation from execution remain intact. Added authoring-contract tests. Verification: `cargo check --workspace` and `cargo clippy --workspace -- -D warnings` passed; `cargo test -p mahcode-agent --lib system_prompts_tests` passed (9 tests). `cargo test --workspace` remains blocked by the existing provider test `opencode_free_tests::test_discover_opencode_free_models_context_window` (missing `context_window_tokens` for `opencode/crouton-alpha-free`); the agent suite passed before the run reached that provider failure. `git diff --check` passed.

**Latest Update (2026-11-04):** Unit 10.23 delivered: added a protected session API for external applications. Clients can create an empty session, submit a message with a 90-second start acknowledgement window, long-poll until the complete session tree is quiescent, inspect/search status and agent details, answer interactive questions, and delete a session tree including transcript files. Sessions reopen for later messages without public run IDs; message IDs support idempotent retries. Model selection falls back to the latest explicit root-session selection, and the API reports running, input-required, completed, failed, and cancelled states while accounting for automatic compaction, retries, subagents, and queued background reports. Added bearer authentication for `/api/v1/*`; non-loopback daemon binds require a token and protect all API routes, while loopback browser requests are guarded against cross-origin/DNS-rebinding access. Added [session API documentation](session-api.md). No frontend files changed. Independent security review found no actionable findings. `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, and `cargo test -p mahcode-server` (221 passed) succeeded. `cargo test --workspace` remains blocked by the existing provider test `opencode_free_tests::test_discover_opencode_free_models_context_window`, which reports missing `context_window_tokens` for `opencode/crouton-alpha-free`; agent and CLI suites passed before the workspace run stopped. `git diff --check` passed, and no Rust file exceeds 1,000 lines.

**Latest Delivery:** Research-grounded skill and agent authoring, including Mahcode web research tools (2026-11-04).

Latest Unit 10.1 verification: `cargo check --workspace`, `cargo test --workspace`, and `cargo clippy --workspace -- -D warnings` pass. Changed Rust files pass targeted `rustfmt --edition 2024 --check`; `git diff --check` passes; all Rust files remain at or below 1,000 lines. The independent GPT-6.1 Sol high-effort UI geometry review reported no actionable findings.

Latest Unit 10.2 verification: `scripts/daemon.sh` now recognizes both `mahcode` and the installed `mc` symlink when locating the local daemon, so its status output agrees with the health endpoint. `bash -n scripts/daemon.sh`, `scripts/daemon.sh status`, and `git diff --check` pass; workspace Rust gates from Unit 10.1 remain green. The running daemon was not restarted for this process-detection-only change.

Latest Unit 9.43 verification: `cargo check --workspace`, `cargo test --workspace` (935 tests), and `cargo clippy --workspace --all-targets -- -D warnings` pass. TUI updates add a bottom-anchored structured question panel, show submitted answers in the transcript, display provider/model in the composer, and allow tool output previews to expand on click. Markdown fenced code blocks now use a slim accent marker and subdued language label without the old rectangular frame or Syntect background fills. Provider failures retry transient transport, rate-limit, and server errors up to configurable `max_provider_retries` (default 10) with an orange countdown; persisted user messages remain available after reconnect. Changed Rust files pass targeted rustfmt checks, `git diff --check` passes, and all Rust files remain below 1,000 lines. The repository-wide `cargo fmt --all -- --check` remains blocked by formatting differences in untouched files.

Latest Unit 9.41 verification: `cargo check --workspace`, `cargo test --workspace` (891 tests), and `cargo clippy --workspace --all-targets -- -D warnings` pass. Transcript text can be selected by dragging; the rendered viewport is frozen and highlighted during the drag, then copied to the system clipboard on mouse-up with the existing copy hint. The selection highlight and snapshot clear on release. Ctrl/Cmd+V reads the system clipboard where the terminal does not provide a bracketed-paste event. Ctrl+Shift+C reaches the TUI copy shortcut while plain Ctrl+C still quits. Rust source files remain at or below the 1,000-line cap.
**Last Updated:** 2026-10-29 (MCP interoperability, durable reports, system prompt catalog, and interactive TUI questions)
**Active Lead Agent:** Orchestrator / Manager

### 2026-10-29 follow-up — project-scoped TUI sessions and transcript visibility
- `mahcode tui` now resolves/resumes a session under the canonical current working directory instead of the daemon's globally newest project; `+ New session` and `/new` create a project-bound session before accepting a message. `mahcode run <prompt>` explicitly creates its session under that same project.
- Verified the misplaced Node.js review profile was at `/Users/nc/work/.mc/agents/nodejs-code-review.md`; moved it to `/Users/nc/work/testproject/.mc/agents/nodejs-code-review.md` and removed the stray copy. Agent-authoring guidance now requires reporting the verified absolute destination.
- Existing-session switches load history before subscribing to live events, and Enter is held while history loads so a stale snapshot cannot clear an optimistic message. Lazily allocated fresh sessions skip history reload, preserving the first sent message.
- Verification: workspace check and Clippy pass; tests were not run. Full-workspace rustfmt check remains blocked by pre-existing formatting differences in untouched files; changed files were formatted directly.

---

## 1. Quick Resume Summary

`mahcode` is a clean, pure-Rust implementation of an autonomous coding agent harness. It adheres to **OpenCode**'s tool contracts and hierarchical subagent session model, while adopting and improving upon **J-Code**'s TUI and markdown rendering capabilities (without J-Code's ~90 micro-crates or 3,000+ line monolithic files).

- **Current Step:** Complete autonomous delivery finished.
- **Binary:** `target/debug/mahcode` (commands: `run`, `serve`, `web`, `tui`, `config`).
- **Web UI:** Embedded React SPA (`http://localhost:4040`).
- **TUI:** Ratatui terminal UI with Syntect syntax highlighting, collapsible Thinking drawer, tool cards, subagent/overseer split drawers, and double-ESC abort.

---

## 2. Roadmap Execution Tracker

| Phase | Description | Status | Progress | Notes |
| :--- | :--- | :--- | :--- | :--- |
| **Phase 0** | Blueprint, Ground Rules & Planning | **DONE** | 100% | `AGENTS.md`, `STATE.md`, roadmap established |
| **Phase 1** | Workspace Setup & `mahcode-core` | **DONE** | 100% | Core models, Thinking, Telemetry, Bus, Tool trait, Hooks (75 tests) |
| **Phase 2** | OpenCode Tooling Suite (`mahcode-tools`) | **DONE** | 100% | `read`, `write`, `edit`, `patch`, `shell`, `glob`, `grep`, `todo`, `question` (93 tests) |
| **Phase 3** | Provider Client & Streaming (`mahcode-provider`) | **DONE** | 100% | OpenAI, Anthropic, Gemini providers with thinking + SSE accumulator (107 tests) |
| **Phase 4** | Session Runner & Subagents (`mahcode-agent`) | **DONE** | 100% | Context assembly, Runner step loop, Subagent engine, Compactor, Overseer (76 tests) |
| **Phase 5** | Daemon Server & API (`mahcode-server`) | **DONE** | 100% | SQLite WAL persistence, JSONL transcripts, Axum REST API, WebSocket event multiplexer, MCP debugger, Daemon lifecycle & assets (71 tests) |
| **Phase 6** | High-Fidelity Web UI (`frontend/`) | **DONE** | 100% | Scaffolding, inline chat, telemetry sidebar, view-only subagent drawer, modals & slash commands, overseer drawer, static embed, a11y review pass |
| **Phase 7** | Terminal TUI Client (`mahcode-tui`) | **DONE** | 100% | Theme, event loop, terminal guard, markdown + syntect, widgets, WebSocket client, split drawers, modals, double-ESC abort, review sign-off (135 tests) |
| **Phase 8** | CLI & Polish (`mahcode-cli`) | **DONE** | 100% | Binary entry point, layered config, daemon auto-spawn, handlers, E2E tests, review sign-off (49 tests) |
| **Phase 9** | TUI OpenCode Polish & End-to-End Live Harness | **DONE** | 100% | Handshake & session binding (9.1), slash commands & modals (9.2), daemon runner dispatch (9.3), input box visual polish (9.4), floating command hints (9.5), focused search modals (9.6), clean transcript & telemetry (9.7), full visual parity pass (9.8), model name decoupling & bracketed paste (9.9), top bar header, telemetry polish, transcript padding, scrollable sessions modal & switching (9.10), 2-column responsive layout, clean header, telemetry sections, wide centered modal (9.11), config-driven provider routing, WireLLM default & transcript line wrapping (9.12), stream interruption, reconnection loader & auto-resume (9.13), session lifecycle — startup picker, lazy creation, background LLM titling, /rename & Ctrl+R, no tabs (9.14) [DONE], 'q' key crash fix, tool checkbox header, markdown tables, header gap & diff viewer (9.15) [DONE], transcript scrolling anchor & tight paragraph spacing (9.16B) [DONE] |

---

## 3. Work Unit Granular Status

### Phase 0: Project Blueprint
- [x] **Unit 0.1**: Analyze OpenCode architecture and J-Code pitfalls.
- [x] **Unit 0.2**: Author root `AGENTS.md` (autonomy directive, file limit rules, test separation, subagent principles).
- [x] **Unit 0.3**: Initialize `docs/STATE.md` and `docs/planning/` documentation.
- [x] **Unit 0.4**: Incorporate Client-Server Daemon architecture with auto-spawn lifecycle.
- [x] **Unit 0.5**: Adopt "Web UI First, TUI Second" roadmap strategy.
- [x] **Unit 0.6**: Establish specialized subagent roster (`rust-coder`, `rust-build-resolver`, `rust-reviewer`, etc.) backed by WireLLM.
- [x] **Unit 0.7**: Mandate commit-and-push to GitHub after every work unit.

### Phase 1: Workspace & Core Contracts (Complete)
- [x] **Unit 1.1**: Initialize root `Cargo.toml` with workspace members and unified dependencies. (`lib_tests.rs` line 6 verified: `use super::VERSION;` — correct import form for an internal test module.)
- [x] **Unit 1.2**: Implement `mahcode-core` session, message, and role models (`model.rs` + separate `model_tests.rs`).
- [x] **Unit 1.3**: Implement event bus (tokio broadcast channel) and system event types (`event.rs` + separate `event_tests.rs`).
- [x] **Unit 1.4**: Define the `AsyncTool` trait, input/output schemas, and execution context (`tool.rs` + `tool_tests.rs`).
- [x] **Unit 1.5**: Define the lifecycle hooks system and watchdog slapping architecture (`hook.rs` + `hook_tests.rs`).
- [x] **Unit 1.6**: Implement Thinking & Telemetry domain models (`TokenUsage`, `Message.thinking`, `ThinkingDelta`, `StepProgress` across `model.rs`, `event.rs`, and sibling test files).
- [x] **Unit 1.7**: Phase 1 independent adversarial code review (`mahcode-reviewer` / `rust-reviewer` — verdict: PASS-WITH-NITS, resolved and signed off).

### Phase 2: OpenCode Tooling Suite (`mahcode-tools`)
- [x] **Unit 2.1**: `mahcode-tools` crate setup + OpenCode-equivalent `read` tool (`read.rs` + `read_tests.rs`), root workspace members updated.
- [x] **Unit 2.2**: Implement `write` tool (`write.rs` + `write_tests.rs`).
- [x] **Unit 2.3**: Implement `edit` tool (`edit.rs` + `edit_tests.rs`, `lib.rs` module export).
- [x] **Unit 2.4**: Implement `patch` tool (`patch.rs` + `patch_tests.rs`, `lib.rs` module export).
- [x] **Unit 2.5**: Implement `shell` tool (`shell.rs` + `shell_tests.rs`, `lib.rs` module export).
- [x] **Unit 2.6**: Implement `glob` and `grep` tools (`glob.rs` + `glob_tests.rs`, `grep.rs` + `grep_tests.rs`, `lib.rs` module export; `regex`, `ignore`, `glob` added to workspace dependencies).
- [x] **Unit 2.7**: Implement `todo` and `question` tools (`todo.rs` + `todo_tests.rs`, `question.rs` + `question_tests.rs`, `lib.rs` module export). `TodoStore` backed by `Arc<tokio::sync::RwLock<Vec<TodoItem>>`; markdown checklist formatting; `QuestionTool` single/multi-select with `is_cancelled` polling and ≥2-option validation.
- [x] **Reviewer nits**: Centralized path resolution (`path.rs` + `path_tests.rs`, exported from `lib.rs`) used by `read`, `write`, `edit`, `patch`; duplicate local `resolve_path` implementations removed; `write` performs atomic writes via sibling temp file (`.tmp.{nanos}`) + `tokio::fs::rename`; removed redundant `#[allow(dead_code)]` on `HunkHeader` in `patch.rs`.

### Phase 3: Provider Client & Streaming (`mahcode-provider`)
- [x] **Unit 3.1**: Provider foundation — crate scaffolding, `ProviderError`, request/stream types, `LlmProvider` trait, sibling test files (`types_tests.rs`, `traits_tests.rs`), root workspace members updated, all gates pass.
- [x] **Unit 3.2**: OpenAI + WireLLM client — `OpenAiConfig` (default base URL, `wirellm()` constructor), `OpenAiProvider` implementing `LlmProvider`, OpenAI chat-completions request serialization (messages, tools, `stream_options: {include_usage: true}`, `reasoning_effort` for thinking config), SSE parsing (`[DONE]`, `reasoning_content`, `content`, `tool_calls`, `usage`), HTTP error mapping (401/429/ApiError), pure `parse_chat_completion_chunk` helper, sibling test file (`openai_tests.rs`), all gates pass.
- [x] **Unit 3.3**: Anthropic client (SSE streaming, `messages` API).
- [x] **Unit 3.4**: Multi-Channel Stream Accumulator and Event Bus Normalizer (`accumulator.rs` + `accumulator_tests.rs`, 6 unit tests).
- [x] **Reviewer nits**: Consolidated duplicate `extract_error_message` into `crate::error::parse_error_response(status, bytes) -> ProviderError` used by both OpenAI and Anthropic `handle_error_response`; OpenAI assistant messages serialize `tool_calls` (`{id, type: "function", function: {name, arguments}}`) covered by a new `request_serializes_assistant_tool_calls` test; removed empty `[dev-dependencies]` from `Cargo.toml`.
- [x] **Unit 3.5**: Gemini client (SSE streaming `streamGenerateContent` endpoint), `GeminiConfig` (`api_key`, `base_url`), `GeminiProvider` implementing `LlmProvider` with thinking mode, function calling, usage metadata demuxing, pure `parse_gemini_sse` parser; `StreamChunk::Done` carries an `Option<String>` finish reason; sibling `gemini_tests.rs`; all gates pass.

### Phase 4: Session Runner & Subagents (`mahcode-agent`)
- [x] **Unit 4.1**: `mahcode-agent` crate setup & context assembler — crate scaffolded and wired into root `Cargo.toml` (`members` + `default-members`, `tempfile` added to workspace dev-dependencies); `error.rs` with `AgentError` (`Provider`, `ToolExecution`, `ToolNotFound`, `Cancelled`, `MaxStepsExceeded`, `ContextTooLarge`, `CompactionFailed`, `SubagentError`, `OverseerError`, `Io`, `Serialization`); `context.rs` with `ContextConfig` and `ContextAssembler::assemble` building system instructions from base prompt + workspace instruction files (e.g. `AGENTS.md`), translating session messages (preserving `thinking` and `token_usage`), propagating `ToolDefinition`s, and enforcing the `max_context_tokens` budget; sibling `context_tests.rs` (10 tests) and `lib_tests.rs` (4 tests); all gates pass.
- [x] **Unit 4.2**: Session runner step loop — `runner.rs` with `CancellationToken`, `RunnerConfig` (`max_steps` default 50, `parallel_tool_execution` default true), `TurnResult` (`Completed`/`QuestionAsked`), `SessionRunner` owning session, provider (`Arc<dyn LlmProvider>`), tool registry, event bus, context assembler, and message transcript; `run_turn` loops: cancel check → append user input → assemble context → stream via `StreamAccumulator` publishing `ThinkingDelta`/`TokenDelta` → append assistant message → return `Completed` on no tool calls, `QuestionAsked` on the `question` tool, else execute tool calls sequentially or concurrently via `join_all`, publish `ToolStarted`/`ToolCompleted`, append `Message::tool` results, enforce `MaxStepsExceeded`; `session()`, `session_mut()`, `messages()`, `tools()`, `tool_definitions()` accessors. Sibling `runner_tests.rs` (9 tests) with a scripted `MockProvider` and `MockTool`: text-only completion in 1 step, tool-calling chain across 2 turns, concurrent parallel execution, question-tool short-circuit, cancellation before start and mid-stream, max-steps boundary (1 and 0), and event-bus observability of thinking/token/tool lifecycle events; `lib.rs` gains `pub mod runner` and re-exports `CancellationToken`, `RunnerConfig`, `SessionRunner`, `TurnResult`; `futures-util` added to `mahcode-agent` dependencies; all gates pass.

- [x] **Unit 4.3**: Subagent engine — `subagent.rs` + `subagent_tests.rs` (16 tests): `AgentProfile` YAML frontmatter parsing, `AgentRegistry` discovery across `.mahcode/agents`, `.opencode/agent`, `~/.config/mahcode/agents`, and `SubagentTool` with foreground (synchronous completion) and background (`tokio::spawn` + `SubagentCompleted` event) modes. Supporting changes: `AsyncTool: Send + Sync` bound in `mahcode-core`, `CancellationToken::shared`, `AgentError::Serialization(String)` + `From<serde_json::Error>`, `ToolRegistry::Debug`; `serde_yaml` added to `mahcode-agent` dependencies; all gates pass.
- [x] **Unit 4.4**: Context compaction engine — `ContextCompactor` (`estimate_tokens`, `should_compact`, `compact`) with `CompactorConfig`/`CompactionResult`, `<conversation-checkpoint>` synthesis preserving the verbatim tail, `SystemEvent::CompactionCompleted` publication, cancellation-safe; sibling `compactor_tests.rs` (9 tests); `Session.messages` added to `mahcode-core`; all gates pass.
- [x] **Unit 4.5**: Overseer engine — `overseer.rs` + `overseer_tests.rs` (16 tests): `OverseerFrequency`/`OverseerRecipe` with YAML frontmatter parsing (`parse_markdown`), default scaffolding (`watcher_template`, `onstop_template`, `compact_template`, `ensure_scaffolded` writing to `<workspace>/.mahcode/overseer/`), `OverseerRunRecord` run tracing, `OverseerConfig`, and `OverseerEngine` (`load_recipes`, `evaluate_recipe`, `get_history`, `start_background_listener` reacting to `TurnCompleted`/`CompactionCompleted`/`SessionIdle`/error events). New `SystemEvent` variants: `OverseerRunCompleted`, `OverseerActionTaken`, `TurnCompleted`, `SessionIdle`. Re-exported from `mahcode-agent` lib root; all gates pass.
- [x] **Unit 4.6**: Phase 4 Review & Sign-Off — Independent audit by `mahcode-reviewer` (PASS-WITH-NITS). Resolved all 4 nits: `overseer.rs` background listener `tokio::select!` cancellation polling and `.expect("overseer lock poisoned")` on RwLock; `subagent.rs` `UNLIMITED_CONTEXT_TOKENS` constant; `runner_tests.rs` comment cleanup. All 351 tests passing. Phase 4 complete!

### Phase 5: Daemon Server & API (`mahcode-server`)
- [x] **Unit 5.1**: `mahcode-server` crate setup & SQLite persistence engine — root `Cargo.toml` members/default-members updated; `crates/mahcode-server/Cargo.toml` (rusqlite, tokio, serde, thiserror, chrono, uuid, tempfile dev-dep); `error.rs` (`ServerError` with `Io`/`Sqlite`/`Serialization`/`DuplicatePath`/`NotFoundSession`/`NotFoundProject`); `db.rs` (`Database` over `Mutex<rusqlite::Connection>`, WAL/NORMAL/foreign_keys ON/busy_timeout 5000 PRAGMAs, full DDL for `projects`/`sessions`/`messages`/`tool_calls`/`overseer_runs` with `ON DELETE CASCADE`, `ProjectRecord`/`SessionRecord`/`MessageRecord`/`ToolCallRecord`/`OverseerRunRecord`, all CRUD methods from the unit spec); `lib.rs` + `lib_tests.rs` (exports + error conversions) and `db_tests.rs` (PRAGMAs, project/session CRUD, subagent hierarchy, messages with thinking + token usage, tool calls, overseer runs, FK cascade) — all gates pass.
- [x] **Unit 5.2**: Structured JSONL transcript engine — `transcript.rs` (`TranscriptEntry` with `step_index`, `timestamp`, `role`, `content`, `thinking`, `tool_calls`, `token_usage`, `duration_ms`; `TranscriptManager` with `base_dir`, `new`, `session_path`, `overseer_path`, `append_step`, `read_steps` with `limit`, `append_overseer_run`, `read_overseer_runs` with `limit`; lazy base-dir creation, single JSON line + `\n` per record, missing file ⇒ empty vec, corrupted lines skipped with a warning); `transcript_tests.rs` (12 tests: directory creation on append, append/read order, missing file empty, last-N limit, overseer append/read, corrupted-line tolerance, optional-field round trip, distinct paths); `lib.rs` gains `pub mod transcript` with `TranscriptEntry`/`TranscriptManager` re-exports and `#[cfg(test)] mod transcript_tests`; `db.rs` adds `Serialize`/`Deserialize` to `OverseerRunRecord` — all gates pass.
- [x] **Unit 5.3**: Axum REST API routes & session controller — `routes.rs` (`AppState`, `build_router`, `ServerError::IntoResponse` mapping to 400/404/409/500; CORS layer), `routes_tests.rs` (12 one-shot router tests covering health, project CRUD, session lifecycle + `project_id` filtering, message listing, transcript read, cancellation triggering, overseer runs with `limit`, models/agents, and 404s), `lib.rs` gains `pub mod routes` with `AppState`/`build_router` re-exports and `#[cfg(test)] mod routes_tests`; `error.rs` adds `ServerError::BadRequest`; `db.rs` records derive `Serialize`/`Deserialize` — all gates pass.
- [x] **Unit 5.4**: WebSocket event multiplexer & real-time streaming — `ws.rs` (`ws_handler` upgrading `GET /api/ws` via `WebSocketUpgrade::on_upgrade`, `ClientCommand` {ping, subscribe, cancel, send_message} and `ServerMessage` {pong, subscribed, event, error} JSON wire protocols with serde tags, `tokio::select!` multiplexing of the broadcast event bus and the client frame stream, per-connection session filtering, MPSC-funneled writes via a dedicated socket writer task), `ws_tests.rs` (8 tests: HTTP 101 upgrade, ping/pong, broadcast delivery, subscription filtering, unfiltered delivery, cancel token, append user message, unknown-session error, invalid-command error), route added to `build_router` in `routes.rs`, `pub mod ws` + `ClientCommand`/`ServerMessage`/`ws_handler` re-exports and `#[cfg(test)] mod ws_tests` in `lib.rs`; `futures-util` added to `mahcode-server` dependencies — all gates pass.
- [x] **Unit 5.5**: Embedded MCP debugger server — `mcp.rs` (JSON-RPC 2.0 model `JsonRpcRequest`/`JsonRpcResponse`/`JsonRpcError`, `handle_mcp_request(state, request)` protocol core: `initialize` → `{protocolVersion: "2024-11-05", capabilities: {resources: {}, tools: {}}, serverInfo: {name: "mahcode-mcp", version: "0.1.0"}}`, `ping` → `{}`, `resources/list` (3 URIs with MIME types), `resources/read` for `mahcode://sessions` (DB JSON), `mahcode://transcript/{id}` (JSONL via `TranscriptManager`), `mahcode://overseer/runs` (DB JSON), `tools/list` (4 debug tools with inputSchemas), `tools/call` for `debug_inspect_session`/`debug_inspect_overseer`/`debug_inject_message`/`debug_cancel_subagent`, unknown method → `-32601`, invalid params → `-32602`); Axum `mcp_handler` mounted at `POST /api/mcp` in `build_router`; `pub mod mcp` + re-exports (`handle_mcp_request`, `mcp_handler`, `JsonRpcRequest`, `JsonRpcResponse`) and `#[cfg(test)] mod mcp_tests` in `lib.rs`; `mcp_tests.rs` (17 tests covering handshake, ping, resource listing/reads, tool listing, all 4 tool calls incl. DB persistence and cancellation, error paths, plus an HTTP one-shot test of the mounted route) — all gates pass.
- [x] **Unit 5.6**: Daemon lifecycle & static Web UI serving — `daemon.rs` (`PidFile` acquire with live-pid detection via `kill -0`, current-PID write, `Drop`-removes-file guard; `DaemonConfig` with `127.0.0.1:4040` defaults; `start_server` acquiring the PID file, opening `Database` + `TranscriptManager`, building the Axum router, binding `TcpListener`, graceful shutdown on a `oneshot` channel or SIGINT/SIGTERM), `assets.rs` (`rust_embed` of `frontend/dist` behind the opt-in `web-ui` feature; `static_handler(uri)` with extension-based MIME detection, SPA fallback to embedded `index.html`, built-in "daemon running" status page `200 OK` when nothing is embedded, `/api` paths preserved as `404`), `routes.rs` `.fallback(static_handler)` on `build_router`, `daemon_tests.rs` (4 tests) + `assets_tests.rs` (3 tests), `lib.rs` modules/re-exports/test modules — all gates pass; `db.rs` `list_messages` tie-break hardened to `rowid` for deterministic same-second ordering.
- [x] **Unit 5.7**: Phase 5 Review & Sign-Off — Independent audit by `mahcode-reviewer` (verdict: PASS-WITH-NITS). Resolved nits: updated `crates/mahcode-server/src/lib.rs` doc comments to reflect all implemented server capabilities; optimized `update_session` handler in `routes.rs` avoiding redundant DB lookups. All 422 tests passing across the workspace; zero clippy warnings. Phase 5 complete!

### Phase 6: High-Fidelity Web UI (`frontend/`) — DONE (100%)
- [x] **Unit 6.1**: Frontend workspace scaffolding & design system — Vite + React 18/19 + TypeScript + Tailwind workspace in `frontend/`, terminal dark theme (zinc/neutral-950 background, cyan accents, subtle 1px borders), UI primitives (`Button`, `Badge`, `Modal`, `Spinner`), typed REST API client (`src/api/client.ts`) mirroring the Rust route contracts, `useWebSocket` hook with auto-reconnect and `SystemEvent` dispatching, and the dark-mode App shell.
- [x] **Unit 6.2**: Inline chat stream — `ThinkingAccordion.tsx` (live timer + spinner collapsing to thought duration with expandable CoT), `ToolCard.tsx` (inline shell cards `$ <cmd>` with collapsible output, file preview, red/green diffs), `MessageItem.tsx` (markdown code blocks + copy button, overseer poke badge + inspect button), `ChatView.tsx` (auto-scrolling viewport, auto-resizing input, interrupt button).
- [x] **Unit 6.3**: Telemetry sidebar & subagent drawer — `Sidebar.tsx` (context usage gauge bar, token metrics table, active subagents list with live timers, MCP status), `SubagentDrawer.tsx` (view-only inspection drawer with persistent notice banner, live logs and zero input controls).
- [x] **Unit 6.4**: Centered command modals + slash commands + double-ESC abort (`frontend/src/components/modals/` with ModelPickerModal, SessionsModal, OverseerModal, QuestionModal, HelpModal + ModalsHost presenter; `useCommandModals`, `useAbortWorkflow`, `useSessionActions` hooks; slash commands `/models` `/sessions` `/overseer` `/summary` `/compact` `/clear` `/help` and double-ESC cancellation in ChatView; interrupted subagent badges in Sidebar & SubagentDrawer). `npm run build` and `npm run lint` pass with zero errors; all files ≤ 500 lines.
- [x] **Unit 6.5**: Overseer inspector drawer & UI integration (`frontend/src/components/sidebar/OverseerDrawer.tsx`, `frontend/src/components/sidebar/OverseerPill.tsx`, `frontend/src/hooks/useOverseer.ts`, `frontend/src/hooks/useSubagents.ts`). Right-hand slide-out drawer with backdrop + Esc-to-close, "Overseer Inspection" header, recipe filter chips, run timeline cards (recipe badge, trigger chip, action badge, duration ms, timestamp), collapsible per-run details (messages digested, Thinking CoT trace via ThinkingAccordion, tool calls via ToolCard), amber-border highlight for the run opened from [Inspect Run]. Top header pill shows "Overseer: Idle"/"Overseer: Active" with pulse animation and opens the drawer; chat [Inspect Run] opens the drawer focused on the run. `GET /api/sessions/:id/overseer/runs` fetched on session change; `overseer_run_completed` WebSocket events refetch history and pulse the pill. App state/events split into `useOverseer` / `useSubagents` hooks to keep App.tsx under the 500-line hard cap. `npm run build` and `npm run lint` pass with zero errors; all files ≤ 500 lines.
- [x] **Unit 6.6**: Embed Web UI into `mahcode-server` — `assets.rs` `rust_embed` folder retargeted from `frontend/dist` to `../../frontend/dist` (resolved relative to the crate manifest dir) with `FrontendAssets` made `pub(crate)` for test enumeration; `assets_tests.rs` split into two `cfg`-gated suites: `without_web_ui` (root serves `DEFAULT_HTML`, client routes serve the default page, router serves non-API routes) and `with_web_ui` (root serves embedded `index.html` containing `<div id="root"></div>` with `text/html` content-type, an embedded JS asset served with `application/javascript`, `/sessions/123` SPA-falls-back to `index.html`, and `build_router` serves root + client routes with 200 OK); `FrontendAssets::iter()` used instead of hard-coded hashed file names. All gates pass both with and without `--features web-ui`.
- [x] **Unit 6.7**: Phase 6 Review & Sign-Off — Independent audit by `frontend-reviewer` (verdict: PASS). All four core criteria verified: design & spacing polish against OpenCode standards, view-only subagent drawer invariant, WCAG AAA/AA contrast ratios, and clean hook/TypeScript patterns with all components under 500 lines. Addressed recommended accessibility polish (aria-labels on search & write-in inputs, polite live announcements for toasts & errors, aria-expanded on sidebar collapse, exhaustive deps in `handleResume`). Phase 6 100% complete!

### Phase 7: Terminal TUI Client (`mahcode-tui`)

- [x] **Unit 7.1**: `mahcode-tui` crate setup — root `Cargo.toml` members + workspace deps (`ratatui = "0.30"`, `crossterm = { "0.29", event-stream }`), `Cargo.toml` for the new crate, `error.rs` (`TuiError`: `Io`, `Crossterm`, `Channel`, `NotActive`), `theme.rs` + `theme_tests.rs` (`TuiTheme` dark palette + `Style` helpers), `event.rs` + `event_tests.rs` (`TuiEvent`, `EventHandler` with crossterm `EventStream` + tick multiplexing, cancellation on `Drop`), `terminal.rs` + `terminal_tests.rs` (`TerminalGuard` RAII raw mode / alternate screen), `lib.rs` + `lib_tests.rs` (public re-exports). All gates pass: `cargo check --workspace`, `cargo test --workspace` (439/439; +17 `mahcode-tui`), `cargo clippy --workspace -- -D warnings` (zero warnings), all files ≤ 1,000 lines.
- [x] **Unit 7.2**: Terminal Markdown & Syntect syntax highlighting — root `Cargo.toml` workspace deps `pulldown-cmark = "0.12"` and `syntect` (default-features off, `default-syntaxes`, `default-themes`, `parsing`, `regex-fancy` — the last is required because `parsing` alone does not pull in a regex engine in syntect 5.3), `crates/mahcode-tui/Cargo.toml` wired both as workspace deps, `src/markdown.rs` (`MarkdownRenderer` with lazily initialized `SyntaxSet`/`ThemeSet` via `OnceLock`, `render(&self, markdown, theme, width) -> Text<'static>` supporting headings H1–H3 with `# `/`## `/`### ` markers in accent+bold, paragraphs with bold/italic/strikethrough/inline-code spans on a distinct surface background, blockquotes with `│ ` muted borders, unordered `• ` and ordered `1. ` lists with nested-indent handling, fenced code blocks in a `┌─ lang ───┐` bordered box with Syntect highlighting from the `base16-ocean.dark` theme and Plain-Text fallback for unknown languages, horizontal rules `───`, and word wrapping at `width`), sibling `src/markdown_tests.rs` (34 tests), `lib.rs` re-export plus `lib_tests.rs` coverage. All gates pass: `cargo check --workspace`, `cargo test -p mahcode-tui` (34/34), `cargo clippy -p mahcode-tui -- -D warnings` (zero warnings), all files ≤ 1,000 lines (`markdown.rs` 722, `markdown_tests.rs` 303).
- [x] **Unit 7.3**: WebSocket client & daemon streaming sync — `crates/mahcode-tui/Cargo.toml` adds `tokio-tungstenite = { workspace = true }`; new `src/client.rs` (`WsClientConfig`, `WsCommand` with `#[serde(tag = "command", rename_all = "snake_case")]`, `WsServerMessage` with `#[serde(tag = "kind", rename_all = "snake_case")]` mirroring `mahcode-server::ws` contracts, `TuiWsError`, fire-and-forget `TuiWsSender`, and `TuiWsClient` dialing via `tokio_tungstenite::connect_async`, auto-subscribing to `session_id` on connect, routing parsed `WsServerMessage`s onto an `mpsc` channel, exposing `next()` + `Stream` impl, and auto-reconnecting with `reconnect_interval` backoff; single-task read/write alternation since tungstenite 0.26 exposes no `WebSocketStream` split); sibling `src/client_tests.rs` (12 tests: wire-format serialization round-trips, default config, ping/pong, subscribe ack + auto-subscribe, server `Event`/`Error` delivery, outbound `Cancel`/`Ping` delivery, sender clone semantics, reconnect resubscribe + post-reconnect event delivery, unparseable-frame skipping, shutdown behavior) all driving a real TCP listener + `tokio_tungstenite::accept_async` server — no mocks; `lib.rs` gains `pub mod client` and re-exports `TuiWsClient`, `TuiWsSender`, `WsClientConfig`, `WsCommand`, `WsServerMessage`, `TuiWsError`; `lib_tests.rs` extended with re-export and `Send + Sync + 'static` coverage. All gates pass: `cargo check --workspace`, `cargo test --workspace` (469/469; +13 `mahcode-tui` vs Unit 7.2), `cargo clippy --workspace -- -D warnings` (zero warnings); largest new file `client_tests.rs` 512 lines (hard cap 1,000; target ≤350 — cohesive test file, intentionally not micro-split).
- [x] **Unit 7.4**: Interactive TUI widgets (Thinking, Tool Cards, Transcript Stream & Input) — `crates/mahcode-tui/src/widgets/` with `thinking.rs` + `thinking_tests.rs` (`ThinkingState` with braille spinner `⠋⠙⠹...`, live timer, summary `Thought for Xs`, collapsible Markdown drawer), `tool_card.rs` + `tool_card_tests.rs` (`ToolCardState` for shell `$ <cmd>`, file preview, unified red/green diffs, subagent chips, collapsible stdout/stderr), `transcript.rs` + `transcript_tests.rs` (`TranscriptItem` for User, Assistant, Overseer poke; `TranscriptState` with auto-scroll and scroll clamping; `TranscriptWidget` inlining markdown, thinking, and tools), `input.rs` + `input_tests.rs` (`InputState` with UTF-8 cursor navigation, history traversal, slash command detection; `InputWidget` with cyan active border and prompt), `widgets/mod.rs` re-exports, wired into `lib.rs` and `lib_tests.rs`. All gates pass: `cargo check --workspace`, `cargo test --workspace` (516/516 tests passing; 94/94 in `mahcode-tui`), `cargo clippy --workspace --all-targets -- -D warnings` (zero warnings); all widget files ≤ 346 lines (hard cap 1,000).
- [x] **Unit 7.5**: Full-screen app layout, modals, and app loop — `layout.rs` + `layout_tests.rs` (header chips: `● Connected`/`Disconnected`, model tag, overseer pill; 70/30 transcript/drawer split; input + keybinding status bands; centered modal rect with min/max bounds), `modals.rs` + `modals_tests.rs` (`TuiModal`: Help, ModelPicker, Sessions, Overseer, Question; `ModalWidget` over a centered floating block with `Clear` backdrop), `app.rs` + `app_tests.rs` (`SidePanelMode`, `AbortState` double-ESC abort machine, `App` with `handle_key_event`, `handle_server_message`, `render`), root re-exports in `lib.rs` + `lib_tests.rs` coverage, `client.rs` gains `#[cfg(test)] TuiWsSender::test_new`. Gates: `cargo check --workspace` pass, `cargo test -p mahcode-tui` 135/135, `cargo test --workspace` 557/557, `cargo clippy --workspace --all-targets -- -D warnings` zero warnings; all new files ≤ 398 lines.

- [x] **Unit 7.6**: Address `rust-reviewer` audit findings for Phase 7 sign-off — `markdown.rs` line 396: replaced byte-chunking + `.expect("ASCII chunks are valid UTF-8")` with `char_indices()`-based UTF-8-safe slicing; line 144: `events.next().expect(...)` → `let Some(event) = events.next() else { break }`; lines 257–266: `.unwrap() else { unreachable!(...) }` → `let Some(Event::Text(text)) = events.next() else { break }` / `let Some(Event::Code(text)) = events.next() else { break }`; `widgets/input.rs` lines 80 & 95: `.unwrap()` → `let c = ...chars().next_back()?` / `let c = ...chars().next()?`; `app.rs` lines 148–158: double-ESC `Armed → Aborted` now dispatches `crate::WsCommand::Cancel { session_id }` via new `App.active_session_id: Option<SessionId>` field (populated from `WsServerMessage::Subscribed`), line 350: `unreachable!()` in side-drawer title match → `("—".to_string(), "—".to_string())` fallback; `terminal.rs` `TerminalGuard::new()`: `enable_raw_mode()` before `execute!(EnterAlternateScreen, EnableMouseCapture)`, and `disable_raw_mode()` is called before returning the error if screen/mouse capture fails; `restore()` also leaves alternate screen and disables mouse capture. All gates pass: `cargo check --workspace`, `cargo test -p mahcode-tui` (135/135), `cargo test --workspace` (557/557), `cargo clippy --workspace --all-targets -- -D warnings` zero warnings; all files ≤ 1,000 lines.

---

### Phase 9: TUI OpenCode Polish & End-to-End Live Harness (IN PROGRESS)

- [x] **Unit 9.1**: TUI Connection Handshake & Auto-Session Creation — `mahcode tui` with no `--session` auto-resolves the most recent session via `GET /api/sessions`, or registers a project via `POST /api/projects` and creates a new "Interactive Session" via `POST /api/sessions`, then binds the WebSocket client to it (`WsClientConfig { session_id: Some(resolved_id) }`) and sets `app.active_session_id`. `TuiWsClient` always sends `Subscribe` on connect, even with `session_id: None`; `App` keeps `active_session_id` when `Subscribed` carries `None` and sets `connected` on `Pong`. (Committed: `82e09c9`).
- [x] **Unit 9.2**: TUI Slash Commands, Modal Navigation & SendMessage Dispatch — `App` gains `active_model` (default `Some("claude-3-7-sonnet")`), `modal_selected`, and `modal_filter`. Enter on the input bar parses slash commands: `/model`/`/models` open `TuiModal::ModelPicker`, `/sessions` opens `TuiModal::Sessions`, `/overseer` opens `TuiModal::Overseer`, `/help` opens `TuiModal::Help`, `/clear` clears transcript, unknown slashes push `TranscriptItem::System` hint; normal messages push `TranscriptItem::User` and dispatch `WsCommand::SendMessage` when `active_session_id` is set. Modal keyboard navigation: `Esc` (close/reset), `Up`/`Down` (navigate), `Enter` (select model/close), filter typing and backspace. Exposes `model_picker_rows()` with 7 rich models + substring filtering. (Committed: `104576f`).
- [x] **Unit 9.3**: Wire WebSocket SendMessage to Agent Execution & Stream into TUI — `crates/mahcode-server/src/dispatch.rs` (`dispatch_turn`: load session + project workspace root → persist user message → `Running` + `SessionStatusChanged` → register `CancellationToken` → 9-tool registry `{read, write, edit, patch, shell, glob, grep, todo, question}` → provider resolution (env keys / WireLLM URL, else `EchoProvider` fallback) → context from `list_messages` → `SessionRunner::run_turn` → persist assistant messages + tool calls → `Idle`/`Faulted` + `SessionStatusChanged` → release token), wired into `ws.rs` (`SendMessage` spawns the turn on `tokio::spawn`); `crates/mahcode-tui/src/app.rs` (`handle_server_message` streams `ThinkingDelta`, `TokenDelta`, `ToolStarted`, `ToolCompleted`, `TurnCompleted`, and `ErrorOccurred` into the transcript, routed to the active session) plus `TranscriptState::replace_at`; tests in `dispatch_tests.rs` and `app_tests.rs`.
- [x] **Unit 9.4**: OpenCode Input Box Visual Refinement — Reworked the TUI input card to match JCode's input box (`crates/jcode-tui/src/tui/ui_input.rs`, lines 2608-2630):
  - `crates/mahcode-tui/src/widgets/input.rs` + `input_tests.rs`: `InputWidget` now renders a dark-surface card (`rgb(18, 18, 20)`) with a **single left accent border** (`Borders::LEFT`, theme accent, bold) instead of a 4-sided rectangle, **2-column left padding**, 1-row top padding (height >= 4) and 1-row bottom padding (height >= 5). The `> Type a message...` placeholder is **removed entirely** — an empty buffer renders nothing. The caret is a **steady vivid-cyan block** (`█`, `rgb(34, 211, 238)` theme accent) drawn every frame — the blink cycle (`tick`, `cursor_visible`, `CURSOR_BLINK_CYCLE`) is retired. The `<Agent> · <Model> · <Reasoning>` subline renders on the bottom row inside the padded card: agent name magenta bold, model name bright bold, reasoning level yellow/green (`theme.warning`).
  - `crates/mahcode-tui/src/app.rs` & `layout.rs`: input band stays 4 rows + 1-row status line; removed `App::tick()` and the `TuiEvent::Tick` arm (no animated state remains).
  - `crates/mahcode-cli/src/handlers.rs`: `Ctrl+C` or `q` breaks the TUI event loop (when the input buffer is empty or outside modals), exiting cleanly through `TerminalGuard` RAII which restores the terminal. Extracted pure `tui_should_quit` helper, unit-tested in `handlers_tests.rs`.
  - `crates/mahcode-cli/src/daemon_mgr.rs`: `open_browser` short-circuits under `cfg!(test)` or when `MAHCODE_NO_BROWSER` is set, so `cargo test` never invokes `/usr/bin open http://127.0.0.1:1/api/health`.
  - Tests: rewritten `input_tests.rs` (card background, single left border, padding, steady cyan caret, no placeholder, subline positions/styles), trimmed blink/placeholder cases from `app_tests.rs`, new `tui_should_quit` cases in `handlers_tests.rs`, new `MAHCODE_NO_BROWSER` case in `daemon_mgr_tests.rs`.
- [x] **Unit 9.5**: Slash Command Floating Autocomplete Popup —
  - `crates/mahcode-tui/src/widgets/commands.rs` + `commands_tests.rs`: `CommandSuggestionsWidget` renders a bordered (`theme.border`), dark-surface (`theme.surface`) popup floating directly above the input bar (`Clear` backdrop so nothing bleeds through), with the top match highlighted via `▶ ` + bold `theme.accent` and descriptions in `theme.text_muted`; `COMMAND_CATALOG` (`/model`/`/models`, `/sessions`, `/overseer`, `/compact`, `/clear`, `/help`) and case-insensitive prefix filtering with substring fallback (`filter_commands`).
  - `crates/mahcode-tui/src/app.rs`: `App.command_suggestions` state, `refresh_suggestions()` recomputed on every keystroke, `execute_suggestion()` opens `TuiModal::ModelPicker`/`Sessions`/`Overseer`/`Help`, clears transcript for `/clear`, pushes a compaction notice for `/compact`, and always clears the input buffer; `Enter` executes the selected match, `Tab` autocompletes into the buffer, `Up`/`Down` navigate, `Esc` dismisses and clears.
  - `crates/mahcode-tui/src/widgets/mod.rs`: `commands` module exported.
  - Tests: `widgets/commands_tests.rs` (filtering incl. alias/case-insensitive/substring-fallback, widget rendering and accent style) and `app_commands_tests.rs` (activation, filtering, navigation, tab autocomplete, enter execution, esc dismissal, unknown-hint fallback, render above input); test helpers in `app_tests.rs` widened to `pub(crate)`.
  - Gates: `cargo check --workspace` pass; `cargo test --workspace` 675/675; `cargo clippy --workspace --all-targets -- -D warnings` zero warnings; all files ≤ 1,000 lines (max `app_tests.rs` 949).
- [x] **Unit 9.6**: Model Picker & Sessions Focused Search Modal (OpenCode Style) —
  - `crates/mahcode-tui/src/modals.rs` rewritten: `ModalRow`/`ModalSection` catalog model (`Recent`, `WireLLM Gateway`, `Anthropic`, `OpenAI`, `Gemini` with provider detail tags) and demo sessions with project tags + status badges; focused-search header (`Select model`/`Select session` left, `esc` right), `Search <filter>█` row with steady cyan block caret (`theme.accent`), bold cyan section headings, full-width inverted selection bar (`bg: theme.accent`, `fg: theme.bg`, bold, `● ` prefix), and a muted bottom action bar (`Connect an integration ctrl+a    Favorite ctrl+f`); live case-insensitive filtering on label/detail/project; `modal_rows`/`modal_row_count` feed `App` selection.
  - `crates/mahcode-tui/src/app.rs`: model selection reads structured rows from `modal_rows` and sets `active_model`/`input.model_label`.
  - `crates/mahcode-tui/src/modals_tests.rs`: 30 tests covering sections, header, search caret, inverted selection bar, detail alignment, bottom bar, filtering, sessions badges.
  - `crates/mahcode-tui/src/app_tests.rs` + new `crates/mahcode-tui/src/app_modals_tests.rs`: modal navigation, selection, filtering, and esc reset; `app_tests.rs` slimmed to 874 lines.
  - Upgrade `ModelPicker` and `Sessions` modals to match OpenCode (user Screenshot 3):
  - Centered floating modal with `Select model` on left and `esc` on right.
  - Dedicated search input line at top: `Search █` with interactive focused cursor and live filtering.
  - Categorized sections: `Recent`, `Providers` / `WireLLM Gateway`, `Anthropic`, `OpenAI`, `Gemini`.
  - Inverted cyan selection highlight bar (`bg-cyan text-black`).
  - Bottom action hints: `Connect an integration ctrl+a    Favorite ctrl+f`.
  - Same pattern applied to `Sessions` modal with project directory badges.
- [x] **Unit 9.7**: Clean Transcript Styling & Live Telemetry —
  - Removed the `"You"` header above user messages in `TranscriptItem::User`; the whole message now renders in a distinct high-contrast color (`Color::Rgb(147, 197, 253)`) with a subtle `› ` prefix.
  - `App` gains `pub session_token_usage: TokenUsage`; `SystemEvent::StepProgress` events are accumulated into it (gated on the active session) and `token_metric()` reports `{total_k:.1}K ({percent}%)` of the 128,000 token context window.
  - `dispatch.rs` already wires `state.event_bus` into `SessionRunner`, which publishes `StepProgress` per step; a new dispatch test verifies the bus emission.
  - The `Tab`-toggled telemetry side panel now renders a rich readout: context-window gauge (`{total} / 128,000 ({percent}%)` with a filled bar), token breakdown (input/output/reasoning/cache read/write), active model and provider, and active subagent count.
  - Telemetry rendering lives in the new `crates/mahcode-tui/src/telemetry.rs` (+ `telemetry_tests.rs`) to keep `app.rs` under the 1,000-line cap (937 lines).
  - Tests: `transcript_tests.rs` verifies `"You"` is gone and user text carries the user color; `app_tests.rs` verifies `StepProgress` accumulation, `token_metric()`, session filtering, and the telemetry drawer readout; `dispatch_tests.rs` verifies `StepProgress` bus emission.
- [x] **Unit 9.8**: Full OpenCode TUI Visual Parity Pass —
  - `crates/mahcode-tui/src/layout.rs`: dropped the top header band; the screen now splits into body (transcript + optional side drawer, full top height), input card, and bottom status line.
  - `crates/mahcode-tui/src/app.rs`: gained `is_running`, `animation_tick`, and `session_title` state; `Esc` while a turn is running sends `WsCommand::Cancel` and stops the animation; `TurnCompleted`/`ErrorOccurred` stop it; `render` moved to the new `render.rs` module.
  - `crates/mahcode-tui/src/render.rs` (new): `App::render` and the OpenCode running animation — `... ▇▇▇▇▇ esc interrupt` with magenta dots, five blocks cycling through a dark-purple→bright-magenta gradient on each tick, and a light-cyan `esc interrupt` hint — rendered at the bottom of the transcript while a turn streams.
  - `crates/mahcode-tui/src/widgets/transcript.rs`: user messages render in a dark-surface card (`#121214`) with a single magenta left border (`rgb(217, 70, 239)`) and text two columns from the bar (no `"You"`, no `>`); a yellow `+ Thought · {elapsed}` indicator (`rgb(234, 179, 8)`) shows while thinking is active; a `<Agent> · <Model> · {duration}s` turn footer (agent magenta bold, model primary, duration muted) renders on completion.
  - `crates/mahcode-tui/src/widgets/input.rs`: the `>` prompt is removed; the buffer starts at the left padding; bottom padding keeps the subline off the bottom edge; steady cyan block caret.
  - `crates/mahcode-tui/src/telemetry.rs`: the `Tab`-toggled panel now matches OpenCode — bold session title, `Context` section with comma-formatted tokens, percent used, and estimated spend (`(input*3 + output*15)/1e6` dollars), `▼ Overseer & MCP` rows (green dot/green text for Active/Connected, gray for Idle), and the project directory (`~/…`) on the bottom row.
  - `crates/mahcode-cli/src/handlers.rs`: the event loop increments `animation_tick` on ticks while a turn is running.
  - Tests: rewritten `layout_tests.rs`, `input_tests.rs`, `transcript_tests.rs`, `telemetry_tests.rs`, `app_tests.rs`; new `app_render_tests.rs`; render tests moved out of `app_tests.rs`.
  - Gates: `cargo check --workspace`, `cargo test --workspace` (708/708), `cargo clippy --workspace --all-targets -- -D warnings` all pass; max file size 875 lines.

- [x] **Unit 9.9**: Model Name Decoupling, Provider Fix, Bracketed Paste & Native Mouse Selection —
  - `crates/mahcode-agent/src/context.rs`: added `pub model: Option<String>` to `ContextConfig`; `assemble` uses `config.model.unwrap_or_else(|| "default")` instead of `session.agent.clone()`.
  - `crates/mahcode-agent/src/context_tests.rs`, `runner_tests.rs`, `subagent.rs`, `subagent_tests.rs`: all `ContextConfig` constructions provide `model`; subagent model assertion updated to `"default"` fallback.
  - `crates/mahcode-server/src/dispatch.rs`: `dispatch_turn(state, session_id, user_content, model)`; new `resolve_default_model()` (WIRELLM_BASE_URL → "wirellm/main", ANTHROPIC_API_KEY → "claude-3-7-sonnet", OPENAI_API_KEY → "gpt-4o", GEMINI_API_KEY → "gemini-2.5-flash", else "echo"); client `model` override wins; model passed to `ContextConfig`.
  - `crates/mahcode-server/src/ws.rs`: `ClientCommand::SendMessage` gains `#[serde(default)] pub model: Option<String>`; forwarded to `dispatch_turn`.
  - `crates/mahcode-tui/src/client.rs`: `WsCommand::SendMessage` gains `#[serde(default)] pub model: Option<String>`.
  - `crates/mahcode-cli/src/handlers.rs`: TUI sends `model: app.active_model.clone()`; `handle_run` sends `model: None`; `resolve_or_create_session` default agent changed from `"coder"` to `"Code"`; event loop handles `TuiEvent::Paste`.
  - `crates/mahcode-tui/src/widgets/input.rs`: default `agent_label` is now `"Code"`; subline renders `Code · <Model> · <reasoning>` (default reasoning `"high"`).
  - `crates/mahcode-tui/src/widgets/input_tests.rs`, `app_tests.rs`, `app_render_tests.rs`, `widgets/transcript_tests.rs`, `lib_tests.rs`: `"Mahcode-Coder"` assertions/fixtures updated to `"Code"`.
  - `crates/mahcode-tui/src/terminal.rs`: removed `EnableMouseCapture`/`DisableMouseCapture` (restores native OS text selection & Cmd+C); `TerminalGuard::new` enables `EnableBracketedPaste`, `restore` disables `DisableBracketedPaste`.
  - `crates/mahcode-tui/src/event.rs`: new `TuiEvent::Paste(String)` variant; `from_crossterm` maps `Event::Paste(text)`.
  - `crates/mahcode-tui/src/app.rs`: new `App::handle_paste(text)` — inserts into `self.input` when no modal is active.
  - `crates/mahcode-tui/src/event_tests.rs`, `app_tests.rs`: new tests verifying paste mapping and paste-into-input (including ignored-while-modal).
  - Gates: `cargo check --workspace` pass; `cargo test --workspace` **711/711**; `cargo clippy --workspace --all-targets -- -D warnings` zero warnings; max file size 898 lines.
- [x] **Unit 9.12**: Config-driven provider routing, WireLLM default & transcript line wrapping — `mahcode-cli` config gains `wirellm_key` and `provider` with defaults `default_model = "wirellm/main"`, `wirellm_url = "http://127.0.0.1:8765/v1"`; `mahcode-server` provider resolution is strictly config-driven (explicit `state.provider` instance → WireLLM gateway from `wirellm_url`/`WIRELLM_BASE_URL` → explicit `OPENAI_API_BASE`/`OPENAI_API_KEY` → `EchoProvider` fallback; ambient `ANTHROPIC_API_KEY`/`GEMINI_API_KEY` scanning removed); `resolve_default_model()` always returns `"wirellm/main"`. `mahcode-tui` `active_model` and `input.model_label` default to `"wirellm/main"`, and `TranscriptItem::System` hints now wrap via `markdown_lines(hint, width)` (styled with `theme.danger` for `"Error:"` hints, `theme.text_muted` otherwise) so they never get truncated at the right boundary. All gates pass: `cargo check --workspace`, `cargo test --workspace` **721/721** (+3 vs Unit 9.11: 1 new dispatch test, 2 new transcript widget tests), `cargo clippy --workspace --all-targets -- -D warnings` zero warnings; max file 898 lines. (Committed: `7da7350`.)
- [x] **Unit 9.12.1**: Normalize WireLLM model ID to `"main"` & update default model — `crates/mahcode-server/src/dispatch.rs`: `resolve_default_model()` now returns `"main"` and `dispatch_turn` strips any `wirellm/` prefix from the chosen model (`chosen_model.strip_prefix("wirellm/").unwrap_or(&chosen_model).to_string()`) before passing the normalized model to `ContextConfig` (which flows into `CompletionRequest::model`); new `wirellm_prefix_is_stripped_from_client_model` dispatch test verifies `CompletionRequest.model == "main"`. `crates/mahcode-cli/src/config.rs`: `default_model` default changed to `Some("main")`. `crates/mahcode-tui/src/app.rs`: `App::default()` sets `active_model` to `Some("main")`. `crates/mahcode-tui/src/widgets/input.rs`: `InputState::default()` sets `model_label` to `"main"`. All corresponding test files updated (`dispatch_tests.rs`, `config_tests.rs`, `lib_tests.rs`, `app_tests.rs`, `app_render_tests.rs`, `input_tests.rs`, `transcript_tests.rs`, `client_tests.rs`). All gates pass: `cargo check --workspace`, `cargo test --workspace` **722/722**, `cargo clippy --workspace --all-targets -- -D warnings` zero warnings; max file `app_tests.rs` 898 lines.
- [x] **Unit 9.13**: Turn completion lifecycle, transcript scrolling, block spacing, tool truncation & subline format — server publishes `TurnCompleted { session_id, duration_ms }` at end of `dispatch_turn`; TUI stops `is_running` + freezes thinking timer on `TurnCompleted`, freezes thinking on first `TokenDelta`, handles `SessionStatusChanged::Idle`, scrolls transcript with Up/Down/PageUp/PageDown (auto-scroll toggles), aligns running animation at `transcript.x + 2`, adds blank-line separators between thinking/markdown/tools, truncates tool output to 5 lines with `... (+N more lines)`, titles tool cards as `✓/●/✗ <tool> <arg>`, and defaults `model_label` to `"WireLLM / main"`.
- [x] **Unit 9.14**: Session lifecycle (startup picker, lazy creation, background LLM titling, /rename & Ctrl+R, NO tabs)
- [x] **Unit 9.15**: Fix 'q' key crash (Ctrl+C only; plain 'q' types into the input buffer), single-line tool card checkbox headers, markdown table rendering, header top gap & OpenCode diff viewer (`crates/mahcode-cli/src/handlers.rs`, `crates/mahcode-tui/src/widgets/tool_card.rs`, `crates/mahcode-tui/src/markdown.rs`, `crates/mahcode-tui/src/layout.rs` + sibling tests).
- [x] **Unit 9.16B**: Fix transcript scrolling anchor (`TranscriptState::scroll_up` anchors `scroll_offset` to `max_scroll - lines` instead of subtracting from `u16::MAX`; `render_user_card` safely handles partially scrolled cards where `start > 0`) and tight paragraph line spacing (zero blank lines between lines wrapped within one paragraph; exactly 1 blank line between distinct paragraphs, headings, and code blocks) in `crates/mahcode-tui/src/widgets/transcript.rs`, `crates/mahcode-tui/src/markdown.rs`, plus tests in `transcript_tests.rs`, `markdown_tests.rs`, `app_tests.rs`.
- [x] **Unit 9.16C**: Register `SubagentTool` in `mahcode-server` — `dispatch_turn` discovers agents across `~/.config/mahcode/agents` (global), `.mahcode/agents` and `.opencode/agent` (project-local, relative to the workspace root) via `AgentRegistry::discover`, builds `SubagentTool` with a parent registry of the base tools, and registers `Arc::new(subagent_tool)` in the turn's `ToolRegistry` (new `dispatch_tests` asserts `subagent` appears in `CompletionRequest::tools`). TUI: `ToolCardWidget` supports the `shell` tool name — `ToolCardState::command()` reads `command` then falls back to `cmd`, `render_lines`/`title_line` route `"bash" | "shell"` to `render_bash`, and `render_generic` skips `null` arguments instead of printing raw `"null"` (new `tool_card_tests` assert shell renders `● shell cargo test` / `✓ shell cargo test` without `null`).
- [x] **Unit 9.16A**: Un-hijack '?' key, 30 FPS tick rate & clean running animation — `'?'` now falls through to `input.insert_char(c)` so users can type question marks freely (help moved to `/help`) in `crates/mahcode-tui/src/app.rs` (+ `app_tests.rs`); `TUI_TICK_RATE` 250 ms → 33 ms (30 FPS) in `crates/mahcode-cli/src/handlers.rs` (+ `handlers_tests.rs`); running animation repositioned to the last transcript row at `areas.transcript.x + 2` / width `areas.transcript.width - 4` with a `Clear` backdrop so it never overlaps the input card border in `crates/mahcode-tui/src/render.rs` (+ `app_render_tests.rs`).
- [x] **Unit 9.17**: Subagent Delegation Block UX & Internal Clipboard Copy — delivered and verified against the committed tree:
  - Subagent delegation cards render the OpenCode header `⚡ <agent> — <task>` running / `✓ <agent> — <task>` done / `✗ <agent> — <task>` failed (`widgets/tool_card.rs` `title_line`; subagent body is empty since the title carries the full header).
  - Subagent inspection drawer (`SidePanelMode::Subagent`) shows `⚡ / ✓ / ✗ <agent> — <status>`; the input bar renders `[Subagent session: view-only]` with a muted border and no caret while inspecting; `Esc`, `Tab`, and `Up` (at top/empty input) return to the main chat; `Backspace`, `Enter`, and typing are disabled in view-only mode (no messages sent to the child session).
  - Internal clipboard copy (`c` key): copies the selected transcript message (first fenced code block body, or full content) to the system clipboard via `pbcopy`/`wl-copy`/`xclip`/`clip` (`clipboard.rs`, injectable `ClipboardCopier` hook); shows `✓ Copied to clipboard` hint expiring after `STATUS_HINT_TTL` ticks; `c` is ignored while typing, while a modal is open, and in view-only subagent mode.
  - `TranscriptState::selected_message()` (explicit selection, falling back to the last item) with tests; `App::tick()` expires transient status hints and is wired into the CLI TUI event loop (`handlers.rs`).
  - Tests: `crates/mahcode-tui/src/clipboard.rs`, `app_clipboard_tests.rs`, `app_subagent_tests.rs`, plus cases in `input_tests.rs`, `tool_card_tests.rs`, `transcript_tests.rs`.
  - All gates pass: `cargo check --workspace`, `cargo test --workspace` **793/793**, `cargo clippy --workspace --all-targets -- -D warnings` zero warnings; `app.rs` 943 lines (< 950 target, < 1000 hard cap).
- [x] **Unit 9.20**: Click-to-Expand Thinking, Collapsed Stream Preview, End-to-End Session Save/Rename/Load & On-the-Fly `spawn_agent` —
  - `crates/mahcode-tui`: enabled terminal mouse capture for clicking `+ Thought · <duration>` / `- Thought · <duration>` headers; added dimmed gray inline stream preview (`[ ...<latest 200 chars>]`) when collapsed; matched OpenCode's expanded thinking block styling with continuous `" │  "` border (`Color::Rgb(58, 58, 66)`) and muted body (`Color::Rgb(150, 150, 160)`).
  - `crates/mahcode-server` & `crates/mahcode-cli`: fixed end-to-end session persistence, automatic renaming of `"Interactive Session"` / `"New session"` on first user message, and full transcript history + tool card + thinking loading on startup and when switching sessions in `/sessions`.
  - `crates/mahcode-agent` & `crates/mahcode-server`: removed hardcoded built-in agent profiles; added `spawn_agent` (alongside `subagent`) supporting both file-based (`path` + `prompt`) and on-the-fly (`name`, `model`, `prompt`, `system_prompt`, `tools`, `mode`) agent synthesis, inheriting and normalizing the parent session's active model (`wirellm/main` -> `main`) so child sessions never fail with `Invalid or unmapped virtual model: default`.
- [x] **Unit 9.21**: Right-Hand Padding Fix, Colorful Subagent Delegation Block (`delegate agent - {name}` / `running agent - {name}`) & Click-to-Open Live View-Only Subagent Session —
  - `crates/mahcode-tui/src/widgets/transcript.rs` & `render.rs`: reserved clean right-hand padding (`width.saturating_sub(3)`) across assistant markdown, thought previews, and tool cards so lines never clip at the right terminal edge.
  - `crates/mahcode-tui/src/widgets/tool_card.rs`: replaced raw-prompt subagent headers with a colorful deep-violet delegation block (`Color::Rgb(28, 20, 48)` surface + `Color::Rgb(168, 85, 247)` accent border) showing `◆ delegate agent - {name}` and `⚡ running agent - {name}` / `✓ running agent - {name} (done)` / `✗ running agent - {name} (failed)` without displaying the raw prompt.
  - `crates/mahcode-agent/src/subagent.rs`, `crates/mahcode-server/src/ws.rs`, `crates/mahcode-tui/src/app.rs` & `app_modal.rs`: emitted `SubagentSpawned`/`SubagentCompleted` in both foreground and background modes, forwarded child subagent streaming and token events over the parent WebSocket subscription, added `SubagentViewState` so clicking the subagent block opens its view-only live session (streaming + token readout), and bound `Arrow Up` (`KeyCode::Up`) to return immediately to the main chat.

### Phase 8: CLI & Polish (`mahcode-cli`) — DONE (100%)
- [x] **Unit 8.1**: `mahcode-cli` crate scaffolding — root `Cargo.toml` members/default-members + `clap`/`toml` workspace deps; `crates/mahcode-cli/Cargo.toml`; `error.rs` (`CliError`: Config/Daemon/Io/Server/Tui/Toml); `config.rs` (`MahcodeConfig`, `load_config` merging defaults → `~/.config/mahcode/config.toml` → `<root>/.mahcode/config.toml` → custom path) + `config_tests.rs` (11 tests); `cli.rs` (`Cli` with global `--model`/`--agent`/`--project`/`--config`, `Commands`: Run/Serve/Web/Tui/Config, `resolved_command()` defaults to Run) + `cli_tests.rs` (12 tests); `lib.rs` + `lib_tests.rs` (4 tests); 27 tests total, all pass, `cargo clippy -p mahcode-cli --all-targets -- -D warnings` zero warnings; all files ≤ 195 lines.
- [x] **Unit 8.2**: Daemon auto-spawn & process lifecycle manager — `daemon_mgr.rs` with `check_daemon_health` (500ms `GET http://{host}:{port}/api/health`, `Ok(true)` on 200 + valid health JSON, `Ok(false)` on connection failure/timeout), `ensure_daemon_running` (no-op when healthy; otherwise prints status, spawns the current executable detached with `serve --port {port} --host {host}`, and polls health until responsive or `timeout` expires), and `open_browser` (`open` on macOS, `xdg-open` on Linux, `cmd /c start` on Windows). `lib.rs` gains `pub mod daemon_mgr` and re-exports all three fns; `daemon_mgr_tests.rs` uses raw-TCP mock health servers covering happy path, non-2xx, invalid JSON, connection refused, and the 500ms timeout; `lib_tests.rs` extended with re-export sanity tests. `cargo check --workspace`, `cargo test -p mahcode-cli` (37/37), and `cargo clippy -p mahcode-cli --all-targets -- -D warnings` all pass clean; `daemon_mgr.rs` 168 / `daemon_mgr_tests.rs` 203 lines (hard cap 1,000; target ≤300).
- [x] **Unit 8.3**: Subcommand handlers & binary entry point — `handlers.rs` (`handle_serve`, `handle_web`, `handle_tui`, `handle_run`, `handle_config`, `dispatch`), `main.rs` binary entry point, `Cargo.toml` `[[bin]]` with `name = "mahcode"` and `mahcode-server/web-ui` feature, `handlers_tests.rs` covering all handlers; fast session-id validation in `handle_tui`.
- [x] **Unit 8.4**: End-to-end CLI integration tests (`tests/cli_e2e_tests.rs`) — `--version`, `--help`, `config` full dump, single-key query, and invalid-key failure; 5 integration tests passing.
- [x] **Unit 8.5**: Final Phase 8 & Full Codebase Audit & Sign-Off — Independent audit by `rust-reviewer` across all 7 workspace crates (verdict: PASS). All quality gates green: 607/607 tests passing, zero clippy warnings, all 118 Rust files under 779 lines (hard cap 1,000), zero inline test modules, OpenCode tool parity, hierarchical subagents, daemon auto-spawn, embedded Web UI, and TUI client delivered! Phase 8 100% complete!

## 4. Verification Gates

| Gate Check | Command | Status |
| :--- | :--- | :--- |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-26, Phase 3 Unit 3.4) |
| Test Suite | `cargo test --workspace` | **Pass — 248/248 tests** (2026-10-26, Phase 3 Unit 3.4; +6 vs Unit 3.3 baseline) |
| Linter | `cargo clippy --workspace --tests -- -D warnings` | **Pass — zero warnings** (2026-10-26, Phase 3 Unit 3.4) |
| Max File Size (<1000 lines) | Script check | **Compliant** — largest file anthropic.rs 552 lines (hard cap 1,000; target 350) |

| Gate Check | Command | Status |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-26, Phase 3 Reviewer Nits) |
| Test Suite | `cargo test --workspace` | **Pass — 249/249 tests** (2026-10-26, Phase 3 Reviewer Nits; +1 vs Unit 3.4 baseline) |
| Linter | `cargo clippy --workspace --tests -- -D warnings` | **Pass — zero warnings** (2026-10-26, Phase 3 Reviewer Nits) |
| Max File Size (<1000 lines) | Script check | **Compliant** — largest file anthropic.rs 532 lines (hard cap 1,000; target 350) |

| Gate Check | Command | Status |
| :--- | :--- | :--- |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 4 Unit 4.2) |
| Test Suite | `cargo test --workspace` | **Pass — 298/298 tests** (2026-10-27, Phase 4 Unit 4.2; +9 vs Unit 4.1 baseline: 9 new `mahcode-agent` runner tests) |
| Linter | `cargo clippy --workspace -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 4 Unit 4.2) |
| Max File Size (<1000 lines) | Script check | **Compliant** — largest file runner_tests.rs 747 lines (hard cap 1,000; target 300–500); workspace max unchanged anthropic.rs 532 lines |
| Max File Size (<1000 lines) | Script check | **Compliant** — largest file context_tests.rs 265 lines in new crate; workspace max unchanged gemini.rs 440 / anthropic.rs 532 lines (hard cap 1,000; target 350) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 4 Unit 4.2 clippy warning fix) |
| Test Suite | `cargo test --workspace` | **Pass - 298/298 tests** (2026-10-27, Phase 4 Unit 4.2 clippy warning fix) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass - zero warnings** (2026-10-27, Phase 4 Unit 4.2 clippy warning fix: converted `loop { match ... { _ => break } }` to `while let Ok(Ok(event)) = ...` in `collect_events`, `crates/mahcode-agent/src/runner_tests.rs:253`) |

| Gate Check | Command | Status |
| :--- | :--- | :--- |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 4 Unit 4.3) |
| Test Suite | `cargo test --workspace` | **Pass — all workspace tests pass** (2026-10-27, Phase 4 Unit 4.3; +16 `mahcode-agent` subagent tests) |
| Linter | `cargo clippy --workspace -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 4 Unit 4.3) |
| Max File Size (<1000 lines) | Script check | **Compliant** — largest files subagent_tests.rs 638 / subagent.rs 572 (hard cap 1,000; target 300–500); workspace max unchanged anthropic.rs 532 lines |

| Gate Check | Command | Status |
| :--- | :--- | :--- |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 4 Unit 4.3 clippy warning fix) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 4 Unit 4.4) |
| Test Suite | `cargo test --workspace` | **Pass — 331/331 tests** (2026-10-27, Phase 4 Unit 4.4; +9 `mahcode-agent` compactor tests + core event variant coverage) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 4 Unit 4.4) |
| Max File Size (<1000 lines) | Script check | **Compliant** — largest files compactor_tests.rs 437 / subagent_tests.rs 638 / subagent.rs 572 (hard cap 1,000; target 300–500); workspace max unchanged anthropic.rs 532 lines |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 4 Unit 4.5) |
| Test Suite | `cargo test --workspace` | **Pass — all workspace tests pass** (2026-10-27, Phase 4 Unit 4.5; +16 `mahcode-agent` overseer tests + 4 new core event variants covered) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 4 Unit 4.5) |
| Max File Size (<1000 lines) | Script check | **Compliant** — largest files overseer.rs 755 / overseer_tests.rs 726 / subagent_tests.rs 638 (hard cap 1,000; target 300–600); workspace max unchanged anthropic.rs 532 lines |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 4 Unit 4.3 clippy warning fix: removed unnecessary `&` borrows on `profile_md(...)` in 5 `std::fs::write` calls in `crates/mahcode-agent/src/subagent_tests.rs` lines 278, 292, 313, 325, 329; `parse_markdown(&str)` call sites keep their required borrow) |
| Max File Size (<1000 lines) | Script check | **Compliant** — largest files subagent_tests.rs 638 / subagent.rs 572 (hard cap 1,000; target 300–500); workspace max unchanged anthropic.rs 532 lines |

| Gate Check | Command | Status |
| :--- | :--- | :--- |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 4 Reviewer Nits — `mahcode-agent`) |
| Test Suite | `cargo test --workspace` | **Pass — 351/351 tests** (2026-10-27, Phase 4 Reviewer Nits) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass - zero warnings** (2026-10-27, Phase 4 Reviewer Nits) |
| Max File Size (<1000 lines) | Script check | **Compliant** — overseer.rs 779 / subagent.rs 580 / runner_tests.rs 743 (hard cap 1,000; target 300–600); workspace max unchanged anthropic.rs 532 lines |

| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 5 Unit 5.1) |
| Test Suite | `cargo test --workspace` | **Pass — 365/365 tests** (2026-10-27, Phase 5 Unit 5.1; +14 `mahcode-server` tests: 5 `lib_tests` + 9 `db_tests`) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass - zero warnings** (2026-10-27, Phase 5 Unit 5.1) |
| Max File Size (<1000 lines) | Script check | **Compliant** — `mahcode-server` largest file db.rs 715 / db_tests.rs 570 (hard cap 1,000; target 300–600); workspace max unchanged overseer.rs 779 lines |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 5 Unit 5.2) |
| Test Suite | `cargo test --workspace` | **Pass — 377/377 tests** (2026-10-27, Phase 5 Unit 5.2; +12 `mahcode-server` transcript tests) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass - zero warnings** (2026-10-27, Phase 5 Unit 5.2) |
| Max File Size (<1000 lines) | Script check | **Compliant** — `mahcode-server` largest file db.rs 716 / db_tests.rs 570; transcript.rs 202 / transcript_tests.rs 339 (hard cap 1,000; target 200–400); workspace max unchanged overseer.rs 779 lines |

| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 5 Unit 5.3) |
| Test Suite | `cargo test --workspace` | **Pass — 390/390 tests** (2026-10-27, Phase 5 Unit 5.3; +13 vs Unit 5.2 baseline: 12 new `mahcode-server` routes tests) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass - zero warnings** (2026-10-27, Phase 5 Unit 5.3) |
| Max File Size (<1000 lines) | Script check | **Compliant** — `mahcode-server` largest file routes_tests.rs 647 / routes.rs 442; db.rs 716; workspace max unchanged overseer.rs 779 lines (hard cap 1,000; target 300–600) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 5 Unit 5.4) |
| Test Suite | `cargo test --workspace` | **Pass — 398/398 tests** (2026-10-27, Phase 5 Unit 5.4; +8 vs Unit 5.3 baseline: 8 new `mahcode-server` ws tests) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass - zero warnings** (2026-10-27, Phase 5 Unit 5.4) |
| Max File Size (<1000 lines) | Script check | **Compliant** — `mahcode-server` ws.rs 247 / ws_tests.rs 358; largest file routes_tests.rs 647 / routes.rs 444; db.rs 716; workspace max unchanged overseer.rs 779 lines (hard cap 1,000; target 300–500) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 5 Unit 5.5) |
| Test Suite | `cargo test --workspace` | **Pass — 415/415 tests** (2026-10-27, Phase 5 Unit 5.5; +17 vs Unit 5.4 baseline: 17 new `mahcode-server` mcp tests) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass - zero warnings** (2026-10-27, Phase 5 Unit 5.5) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 5 Unit 5.6) |
| Test Suite | `cargo test --workspace` | **Pass — 422/422 tests** (2026-10-27, Phase 5 Unit 5.6; +7 vs Unit 5.5 baseline: 3 `assets_tests` + 4 `daemon_tests`) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass - zero warnings** (2026-10-27, Phase 5 Unit 5.6) |
| Max File Size (<1000 lines) | Script check | **Compliant** — `mahcode-server` mcp.rs 568 / mcp_tests.rs 612; routes.rs 446; largest file routes_tests.rs 647; workspace max unchanged overseer.rs 779 lines (hard cap 1,000; target 300–600) |

| Gate Check | Command | Status |
| :--- | :--- | :--- |
| Compilation | `npm run build` (`tsc && vite build`) in `frontend/` | **Pass — zero TypeScript errors** (2026-10-27, Phase 6 Unit 6.2) |
| Linter | `npm run lint` in `frontend/` | **Pass — zero errors** (2026-10-27, Phase 6 Unit 6.2) |
| Compilation | `npm run build` (`tsc && vite build`) in `frontend/` | **Pass — zero TypeScript errors** (2026-10-27, Phase 6 Unit 6.4) |
| Linter | `npm run lint` in `frontend/` | **Pass — zero errors** (2026-10-27, Phase 6 Unit 6.4) |
| Max File Size (<500 lines) | Script check | **Compliant** — largest frontend file App.tsx 494 lines (hard cap 500; target 350) (2026-10-27, Phase 6 Unit 6.4) |
| Compilation | `npm run build` (`tsc && vite build`) in `frontend/` | **Pass — zero TypeScript errors** (2026-10-27, Phase 6 Unit 6.5) |
| Linter | `npm run lint` in `frontend/` | **Pass — zero errors** (2026-10-27, Phase 6 Unit 6.5) |
| Max File Size (<500 lines) | Script check | **Compliant** — largest frontend file App.tsx 421 / OverseerDrawer.tsx 294 / ChatView.tsx 356 lines (hard cap 500; target 350) (2026-10-27, Phase 6 Unit 6.5) |

| Gate Check | Command | Status |
| :--- | :--- | :--- |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-26, Phase 1 Reviewer Nits) |
| Test Suite | `cargo test --workspace` | **Pass — 75/75 tests** (2026-10-26, Phase 1 Reviewer Nits) |
| Linter | `cargo clippy --workspace -- -D warnings` | **Pass** (2026-10-26, Phase 1 Reviewer Nits) |
| Max File Size (<350 lines) | Script check | **Compliant** — hook.rs 279, hook_tests.rs 308, hook_serde_tests.rs 107, event.rs 211, event_tests.rs 293, event_serde_tests.rs 226, model.rs 328, model_tests.rs 341, tool.rs 230, tool_tests.rs 380, lib.rs 42, lib_tests.rs 12 |

| Gate Check | Command | Status |
| :--- | :--- | :--- |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 6 Unit 6.6) |
| Test Suite | `cargo test -p mahcode-server` | **Pass — 71/71** (2026-10-27, Phase 6 Unit 6.6; 3 `without_web_ui` assets tests) |
| Test Suite | `cargo test -p mahcode-server --features web-ui` | **Pass — 72/72** (2026-10-27, Phase 6 Unit 6.6; 4 `with_web_ui` assets tests incl. embedded asset content-type) |
| Linter | `cargo clippy --workspace -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 6 Unit 6.6) |
| Linter | `cargo clippy -p mahcode-server --features web-ui -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 6 Unit 6.6) |
| Max File Size (<1,000 lines) | `wc -l` script check | **Compliant** — assets.rs 112 / assets_tests.rs 252 lines (hard cap 1,000) |

| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 7 Unit 7.1) |
| Test Suite | `cargo test --workspace` | **Pass — 439/439 tests** (2026-10-27, Phase 7 Unit 7.1; +17 `mahcode-tui`) |
| Linter | `cargo clippy --workspace -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 7 Unit 7.1) |
| Max File Size (<1,000 lines) | `wc -l` script check | **Compliant** — largest `mahcode-tui` file event.rs 125 lines (hard cap 1,000; target ≤300) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 7 Unit 7.2) |
| Test Suite | `cargo test -p mahcode-tui` | **Pass — 34/34 `mahcode-tui` tests** (2026-10-27, Phase 7 Unit 7.2; workspace `cargo test --workspace`: 456/456) |
| Linter | `cargo clippy -p mahcode-tui -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 7 Unit 7.2) |
| Max File Size (<1,000 lines) | `wc -l` script check | **Compliant** — largest `mahcode-tui` files markdown.rs 722 / markdown_tests.rs 303 (hard cap 1,000; target ≤350) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 7 Unit 7.3) |
| Test Suite | `cargo test --workspace` | **Pass — 469/469 tests** (2026-10-27, Phase 7 Unit 7.3; +13 `mahcode-tui`: 47/47 crate tests) |
| Linter | `cargo clippy --workspace -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 7 Unit 7.3) |
| Max File Size (<1,000 lines) | `wc -l` script check | **Compliant** — largest `mahcode-tui` files markdown.rs 722 / client_tests.rs 512 / markdown_tests.rs 303 (hard cap 1,000; target ≤350; client_tests.rs is a cohesive test file kept intact rather than micro-split) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 7 Unit 7.4) |
| Test Suite | `cargo test --workspace` | **Pass — 516/516 tests** (2026-10-27, Phase 7 Unit 7.4; 94/94 in `mahcode-tui`) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 7 Unit 7.4) |
| Max File Size (<1,000 lines) | `wc -l` script check | **Compliant** — all widget files ≤ 346 lines (hard cap 1,000; target ≤350) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 7 Unit 7.5) |
| Test Suite | `cargo test --workspace` | **Pass — 557/557 tests** (2026-10-27, Phase 7 Unit 7.5; `mahcode-tui` 135/135) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 7 Unit 7.5) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — new `mahcode-tui` files ≤ 398 lines (`app.rs` 398, `app_tests.rs` 349; hard cap 1,000) |

| Gate Check | Command | Status |
| :--- | :--- | :--- |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 7 Unit 7.6) |
| Test Suite | `cargo test -p mahcode-tui` | **Pass — 135/135 `mahcode-tui` tests** (2026-10-27, Phase 7 Unit 7.6; workspace `cargo test --workspace`: 557/557) |
| Linter | `cargo clippy -p mahcode-tui --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 7 Unit 7.6) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 7 Unit 7.6) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — all `mahcode-tui` files ≤ 400 lines (hard cap 1,000) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 8 Unit 8.1) |
| Test Suite | `cargo test -p mahcode-cli` | **Pass — 27/27 `mahcode-cli` tests** (2026-10-27, Phase 8 Unit 8.1; workspace `cargo test --workspace`: 584/584) |
| Linter | `cargo clippy -p mahcode-cli --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 8 Unit 8.1) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — largest new file cli_tests.rs 195 lines (hard cap 1,000; target ≤350) |

| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 8 Unit 8.2) |
| Test Suite | `cargo test -p mahcode-cli` | **Pass — 37/37 `mahcode-cli` tests** (2026-10-27, Phase 8 Unit 8.2) |
| Linter | `cargo clippy -p mahcode-cli --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 8 Unit 8.2) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — `daemon_mgr.rs` 168 / `daemon_mgr_tests.rs` 203 lines (hard cap 1,000; target ≤300) |

| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 8 Unit 8.3) |
| Test Suite | `cargo test -p mahcode-cli` | **Pass — 44/44 `mahcode-cli` tests** (2026-10-27, Phase 8 Unit 8.3; workspace `cargo test --workspace`: 602/602) |
| Binary Build | `cargo build --bin mahcode` | **Pass — `mahcode` binary builds and runs** (`mahcode config` / `mahcode config server_port` / unknown-key error all verified) |
| Linter | `cargo clippy -p mahcode-cli --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 8 Unit 8.3) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — `handlers.rs` 330 / `handlers_tests.rs` 234 / `main.rs` 34 / `lib.rs` 41 (hard cap 1,000; target ≤350) |

| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 8 Unit 8.3 TTY hang fix) |
| Test Suite | `cargo test -p mahcode-cli` | **Pass — 44/44 `mahcode-cli` tests** (2026-10-27, Phase 8 Unit 8.3 TTY hang fix: `handle_run_without_prompt_delegates_to_tui` drops the daemon shutdown sender after 100ms so `client.next()` yields `None` on TTY stdout instead of hanging for 10s; accepts `Ok(())` or `Err(CliError::Tui(_))`) |
| Linter | `cargo clippy --workspace -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 8 Unit 8.3 TTY hang fix) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 8 Unit 8.3 session_id validation moved to top of `handle_tui`) |
| Test Suite | `cargo test --workspace` | **Pass — 602/602 tests** (2026-10-27, Phase 8 Unit 8.3 session_id validation moved to top of `handle_tui`; `cargo test -p mahcode-cli`: 44/44) |
| Linter | `cargo clippy --workspace -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 8 Unit 8.3 session_id validation moved to top of `handle_tui`) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — `handlers.rs` 330 / `handlers_tests.rs` 234 (hard cap 1,000; target ≤350) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 8 Unit 8.5 Final Audit) |
| Test Suite | `cargo test --workspace` | **Pass — 607/607 tests** (2026-10-27, Phase 8 Unit 8.5 Final Audit: 49/49 CLI tests incl. 5 E2E tests) |
| Binary Build | `cargo build --bin mahcode` | **Pass — `mahcode` 0.1.0 binary with embedded Web UI** |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 8 Unit 8.5 Final Audit) |
| Code Audit | Independent review by `rust-reviewer` | **Pass — 0 violations** across all 5 dimensions (OpenCode tool parity, subagent hierarchy, daemon auto-spawn, Web UI embedding, TUI, Overseer supervisor) |
| Max File Size (<1000 lines) | `wc -l` workspace scan | **Compliant** — all 118 files ≤ 779 lines (hard cap 1,000) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 9 Unit 9.1) |
| Test Suite | `cargo test --workspace` | **Pass — 612/612 tests** (2026-10-27, Phase 9 Unit 9.1; `mahcode-cli` 49/49 incl. 3 new session-resolution tests) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 9 Unit 9.1) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — `handlers.rs` 445 / `handlers_tests.rs` 394 lines (hard cap 1,000; target ≤400) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 9 Unit 9.2) |
| Test Suite | `cargo test --workspace` | **Pass — 630/630 tests** (2026-10-27, Phase 9 Unit 9.2; `mahcode-tui` 155/155 incl. 18 new slash-command, dispatch, and modal tests) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 9 Unit 9.2) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — `app.rs` 516 / `app_tests.rs` 628 / `modals.rs` 350 / `modals_tests.rs` 270 (hard cap 1,000) |

| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 9 Unit 9.3) |
| Test Suite | `cargo test --workspace` | **Pass — 649/649 tests** (2026-10-27, Phase 9 Unit 9.3; +19 vs Unit 9.2 baseline: 6 new `mahcode-server` dispatch tests, 10 new `mahcode-tui` app tests, 2 new transcript widget tests) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 9 Unit 9.3) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — all files ≤ 901 lines (hard cap 1,000) |

| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 9 Unit 9.4 Refinement) |
| Test Suite | `cargo test --workspace` | **Pass — 660/660 tests** (2026-10-27, Phase 9 Unit 9.4 Refinement: `mahcode-tui` 175/175 incl. rewritten input widget tests; `mahcode-cli` 53/53 incl. `tui_should_quit` and `MAHCODE_NO_BROWSER` tests) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 9 Unit 9.4 Refinement) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — `app_tests.rs` 949 / `app.rs` 744 lines (hard cap 1,000; target ≤400) |

| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 9 Unit 9.5) |
| Test Suite | `cargo test --workspace` | **Pass — 675/675 tests** (2026-10-27, Phase 9 Unit 9.5; +15 vs Unit 9.4 baseline: 25 new `mahcode-tui` tests) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 9 Unit 9.5) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — `app.rs` 890 / `app_tests.rs` 949 lines (hard cap 1,000; target ≤400) |

| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 9 Unit 9.6) |
| Test Suite | `cargo test --workspace` | **Pass — 683/683 tests** (2026-10-27, Phase 9 Unit 9.6; +8 vs Unit 9.5 baseline: `mahcode-tui` 198/198 incl. 30 new modals tests + 6 new app modal tests) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 9 Unit 9.6) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — `app.rs` 892 / `app_tests.rs` 874 lines; new `app_modals_tests.rs` 123 lines (hard cap 1,000) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 9 Unit 9.7) |
| Test Suite | `cargo test --workspace` | **Pass — 692/692 tests** (2026-10-27, Phase 9 Unit 9.7; +9 vs Unit 9.6 baseline: 2 new transcript tests, 4 new app tests, 3 new telemetry tests, 1 new dispatch test) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 9 Unit 9.7) |

| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 9 Unit 9.8) |
| Test Suite | `cargo test --workspace` | **Pass — 708/708 tests** (2026-10-27, Phase 9 Unit 9.8; +16 vs Unit 9.7 baseline: rewritten layout/input/transcript/telemetry tests, new app_render_tests) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 9 Unit 9.8) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `app_tests.rs` 875 / `app.rs` 801 lines (hard cap 1,000) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — `app.rs` 937 / `app_tests.rs` 994 lines; new `telemetry.rs` 91 / `telemetry_tests.rs` 97 lines (hard cap 1,000) |

| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 9 Unit 9.9) |
| Test Suite | `cargo test --workspace` | **Pass — 711/711 tests** (2026-10-27, Phase 9 Unit 9.9; +3 vs Unit 9.8 baseline: 1 new event paste test, 3 new app paste tests) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 9 Unit 9.9) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `app_tests.rs` 898 lines (hard cap 1,000) |

| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 9 Unit 9.10) |
| Test Suite | `cargo test --workspace` | **Pass — 717/717 tests** (2026-10-27, Phase 9 Unit 9.10; +6 vs Unit 9.9 baseline: new header, drawer padding, scrolling modal, sessions switching, and transcript padding tests) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 9 Unit 9.10) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `app_tests.rs` 898 lines (hard cap 1,000) |

| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 9 Unit 9.11) |
| Test Suite | `cargo test --workspace` | **Pass — 718/718 tests** (2026-10-27, Phase 9 Unit 9.11; +1 vs Unit 9.10 baseline: new wide-terminal layout test) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 9 Unit 9.11) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `app_tests.rs` 898 lines (hard cap 1,000) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 9 Unit 9.12) |
| Test Suite | `cargo test --workspace` | **Pass — 721/721 tests** (2026-10-27, Phase 9 Unit 9.12; +3 vs Unit 9.11 baseline: 1 new dispatch test, 2 new transcript widget tests) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 9 Unit 9.12) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `app_tests.rs` 898 lines (hard cap 1,000) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 9 Unit 9.12.1) |
| Test Suite | `cargo test --workspace` | **Pass — 722/722 tests** (2026-10-27, Phase 9 Unit 9.12.1; +1 vs Unit 9.12 baseline: new `wirellm_prefix_is_stripped_from_client_model` dispatch test) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 9 Unit 9.12.1) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `app_tests.rs` 898 lines (hard cap 1,000) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 9 Unit 9.13) |
| Test Suite | `cargo test --workspace` | **Pass — 732/732 tests** (2026-10-27, Phase 9 Unit 9.13; +10 vs Unit 9.12.1 baseline: new scrolling, thinking-freeze, session-status, tool-title, truncation, and block-spacing tests) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 9 Unit 9.13) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `app_tests.rs` 994 lines (hard cap 1,000) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 9 Unit 9.14) |
| Test Suite | `cargo test --workspace` | **Pass — 737/737 tests** (2026-10-27, Phase 9 Unit 9.14; +5 vs Unit 9.13 baseline: new lazy-creation, titling, rename, and session-status tests) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 9 Unit 9.14) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `app.rs` 957 lines (hard cap 1,000) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 9 Unit 9.15) |
| Test Suite | `cargo test --workspace` | **Pass — 739/739 tests** (2026-10-27, Phase 9 Unit 9.15; +17 vs Unit 9.14 baseline: new 'q'-guard, tool card header/diff, markdown table, layout gap, and render tests) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 9 Unit 9.15) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `app.rs` 957 / `markdown.rs` 881 lines (hard cap 1,000) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 9 Unit 9.16B) |
| Test Suite | `cargo test --workspace` | **Pass — 746/746 tests** (2026-10-27, Phase 9 Unit 9.16B; +7 vs Unit 9.15 baseline: 4 new transcript tests incl. scrolling anchor + partially-scrolled user card, 4 new markdown tight-spacing tests, app scroll test re-based on anchor semantics) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 9 Unit 9.16B) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `app.rs` 954 lines (hard cap 1,000) |

| Phase 9 Unit 9.18 | Queued Messages UX with Edit & Delete | **DONE** | 100% | Messages sent while agent is running queue with `[Queued]` badge; focused queued messages editable with `e`/`Enter` and deletable with `x`/`Backspace`; auto-dispatching next queued turn on `TurnCompleted`/`SessionIdle`; modular `app_queue.rs` & `app_queued_tests.rs` (302 tests in `mahcode-tui`, 791/791 workspace tests pass) (Phase 9 Unit 9.18) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 9 Unit 9.18) |
| Test Suite | `cargo test --workspace` | **Pass — 791/791 tests** (2026-10-27, Phase 9 Unit 9.18; all 14 queued messages unit tests pass) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 9 Unit 9.18) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `app.rs` 955 lines (hard cap 1,000) |
| Test Suite | `cargo test --workspace` | **Pass — 777/777 tests** (2026-10-27, Phase 9 clippy warning fix; no test changes, all existing tests pass) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 9 clippy warning fix: `clippy::type_complexity` resolved via new `ClipboardCopier` type alias used in `app.rs` and `app_clipboard_tests.rs`; `clippy::items_after_test_module` resolved by moving `item_copy_text` and `first_fenced_code_block` before the `clipboard_tests` module in `clipboard.rs`) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `app.rs` 954 / `clipboard.rs` 184 / `app_clipboard_tests.rs` 188 lines (hard cap 1,000) |
| Phase 9 Unit 9.19 | OpenCode Thinking, Split Diff & Input Navigation Parity | **DONE** | 100% | Persistent `+ Thought · <duration>` blocks with OpenCode `Locale.duration` formatting (`201ms`, `4.9s`, `1m 15s`), timer freeze on `ToolStarted` and multi-step transitions, expandable `- Thought` reasoning body via `Ctrl+T` / `/thinking`, blank-line block padding before tool cards, OpenCode `#141414` `BlockTool` (`← Edit <path>`) with context-aware side-by-side split diff, empty SSE delta filtering in `mahcode-provider`, and full input cursor navigation (`Left`/`Right`/`Alt`+`Backspace`/`Cmd`+`Backspace`) |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 9 Unit 9.19) |
| Test Suite | `cargo test --workspace` | **Pass — 310/310 `mahcode-tui` tests, all workspace tests passing** (2026-10-27, Phase 9 Unit 9.19) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 9 Unit 9.19) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `app_tests.rs` 979 / `app.rs` 976 / `tool_card.rs` 811 lines (hard cap 1,000) |

| Phase 9 Unit 9.22 | Full-Session Top Scrolling & Multi-Turn Tool Context Reconstruction | **DONE** | 100% | Fixed `TranscriptState::scroll_up` and `scroll_down` so repeated upward scrolling walks all the way to `scroll_offset == 0` (the very top of the session) instead of re-anchoring at `max_scroll - lines`; reconstructed `tool_calls` and paired `Role::Tool` `tool_results` in `dispatch::load_session_history` across multi-turn sessions; refined `system_instructions` so conversational turns do not proactively scan leftover workspace files or spawn subagents unprompted |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-27, Phase 9 Unit 9.22) |
| Test Suite | `cargo test --workspace` | **Pass — 312/312 `mahcode-tui` tests, all workspace tests passing** (2026-10-27, Phase 9 Unit 9.22) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-27, Phase 9 Unit 9.22) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `app.rs` 982 / `app_tests.rs` 979 / `transcript.rs` 958 lines (hard cap 1,000) |
| Phase 9 Unit 9.23 | Persistent SQLite Storage in `~/.local/share/mahcode` | **DONE** | 100% | Moved daemon SQLite database (`mahcode.db`), transcripts (`transcripts/`), and PID file from `std::env::temp_dir()` (wiped by macOS on reboot) to `~/.local/share/mahcode/` per ADR-006; ensured `Database::open` and `PidFile::acquire` auto-create parent directories; validated listen address before touching PID/DB in `start_server` |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-28, Phase 9 Unit 9.23) |
| Test Suite | `cargo test --workspace` | **Pass — all workspace tests passing** (2026-10-28, Phase 9 Unit 9.23) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-28, Phase 9 Unit 9.23) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `app.rs` 982 / `app_tests.rs` 979 / `transcript.rs` 958 lines (hard cap 1,000) |
| Phase 9 Unit 9.24 | Subagent Block Padding/Spinner/Error & Sessions Modal Polish | **DONE** | 100% | Added 1-row top & bottom internal padding to `render_subagent_block`, animated braille spinner (`⠋`..`⠏`) while running, green `✓` on completion, and crimson-red surface/border/text (`✗ running agent - {name} (failed)`) on error; ordered `/sessions` newest-first, added `Padding::new(2, 2, 1, 1)` and grayish border (`Rgb(96, 96, 112)`) to `ModalWidget`, and stripped raw project UUIDs |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-28, Phase 9 Unit 9.24) |
| Test Suite | `cargo test --workspace` | **Pass — 312/312 `mahcode-tui` tests, all workspace tests passing** (2026-10-28, Phase 9 Unit 9.24) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-28, Phase 9 Unit 9.24) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `app.rs` 982 / `app_tests.rs` 979 / `transcript.rs` 958 / `tool_card.rs` 944 lines (hard cap 1,000) |
| Phase 9 Unit 9.25 | Auto-Scroll Bottom Pinning & Status-Bar Compact Running Indicator | **DONE** | 100% | Enabled `auto_scroll = true` by default in `App::default()`, `SubagentViewState::default()`, and `TranscriptState::clear()`, and auto-pinned `push`/`replace_at` to `u16::MAX` whenever the viewport is at the end (`scroll_offset >= max_scroll`) or a new message is submitted; removed the misaligned `... █████ esc interrupt` overlay from the transcript area, hid `Press ESC again to abort` when the session is idle, and rendered a compact `▪▪▪ thinking... · esc to abort` gradient indicator in the bottom-left status bar only while running |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-28, Phase 9 Unit 9.25) |
| Test Suite | `cargo test --workspace` | **Pass — 312/312 `mahcode-tui` tests, all workspace tests passing** (2026-10-28, Phase 9 Unit 9.25) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-28, Phase 9 Unit 9.25) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `app.rs` 990 / `app_tests.rs` 976 / `transcript.rs` 971 lines (hard cap 1,000) |
| Phase 9 Unit 9.26 | Markdown Table Borders, Bold Headings & Tight-List Inline Formatting | **DONE** | 100% | Rendered Markdown headings (`#`–`######`) as clean bold text without raw `#` markers; added full dim box borders (`┌───┬───┐`, `│`, `├───┼───┤`, `└───┴───┘`, `Rgb(82, 82, 91)`), inline cell styling (`**bold**`, `*italic*`, `` `code` ``), and Unicode display-width alignment (for wide glyphs like `✅`) to `render_table` and `draw_lines`; fixed `render_blocks` and `wrap_inlines` so tight list items starting with `**bold**` / `*italic*` / `` `code` `` retain their styles without inserting phantom spaces before punctuation or bleeding code backgrounds onto preceding spaces |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-28, Phase 9 Unit 9.26) |
| Test Suite | `cargo test --workspace` | **Pass — 313/313 `mahcode-tui` tests, all workspace tests passing** (2026-10-28, Phase 9 Unit 9.26) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-28, Phase 9 Unit 9.26) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `app.rs` 990 / `transcript.rs` 979 / `app_tests.rs` 976 / `markdown.rs` 941 lines (hard cap 1,000) |
| Phase 9 Unit 9.27 | `/new` and `/rename` Slash Commands & Persistent Session Rename | **DONE** | 100% | Added `/new` ("Start a new session") and `/rename` ("Rename current session") to `COMMAND_CATALOG`, `execute_suggestion`, and `App::handle_key_event`; wired bare `/rename` to open the prefilled Rename session modal and `/rename <title>` to rename directly; persisted session renames to the daemon SQLite database via `PATCH /api/sessions/{id}` |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-28, Phase 9 Unit 9.27) |
| Test Suite | `cargo test --workspace` | **Pass — 314/314 `mahcode-tui` tests, all workspace tests passing** (2026-10-28, Phase 9 Unit 9.27) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-28, Phase 9 Unit 9.27) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `app.rs` 993 / `transcript.rs` 979 / `app_tests.rs` 976 / `markdown.rs` 942 lines (hard cap 1,000) |
| Phase 9 Unit 9.28 | Multi-Byte UTF-8 / Cyrillic Cursor Positioning | **DONE** | 100% | Fixed `InputWidget::render` (`input.rs`) and `render_list_modal` (`modals.rs`) to compute cursor column offsets from Unicode display width (`Span::raw(&self.state.buffer[..end]).width()`) rather than UTF-8 byte indices (`self.state.cursor` / `filter.len()`), and updated `write_line` to advance by glyph display width |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-28, Phase 9 Unit 9.28) |
| Test Suite | `cargo test --workspace` | **Pass — 315/315 `mahcode-tui` tests, all workspace tests passing** (2026-10-28, Phase 9 Unit 9.28) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-28, Phase 9 Unit 9.28) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `app.rs` 993 / `transcript.rs` 979 / `app_tests.rs` 976 / `tool_card.rs` 944 / `markdown.rs` 942 lines (hard cap 1,000) |
| Phase 9 Unit 9.29 | OpenCode Streaming Compaction (`dispatch_compact`) & Token Recalculation | **DONE** | 100% | Added `WsCommand::Compact` / `ClientCommand::Compact` and dedicated `crates/mahcode-server/src/dispatch_compact.rs` module; wired `/compact` in TUI (`handle_slash_command` / `execute_suggestion`) to stream thinking (`ThinkingDelta`) and structured Markdown compaction summary (`TokenDelta`) live into the transcript; persisted both the visual assistant summary and a `<conversation-checkpoint>` system anchor so subsequent LLM turns start from the checkpoint while preserving full visual scrollback; recalculated `session_token_usage` on `CompactionCompleted` and session reload |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-28, Phase 9 Unit 9.29) |
| Test Suite | `cargo test --workspace` | **Pass — 316/316 `mahcode-tui` tests, all workspace tests passing** (2026-10-28, Phase 9 Unit 9.29) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-28, Phase 9 Unit 9.29) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `transcript.rs` 979 / `app_tests.rs` 976 / `app.rs` 959 / `tool_card.rs` 944 / `markdown.rs` 942 lines (hard cap 1,000) |
| Phase 9 Unit 9.30 | Transcript Windowed Lazy Offloading, Lazy Loading & Single-Pass Rendering | **DONE** | 100% | Added `MAX_ACTIVE_ITEMS` (`50`), `LAZY_LOAD_STEP` (`25`), and `window_start` to `TranscriptState` so long sessions lazily offload older messages from the per-frame Markdown/Syntect render pass while pinned to the bottom, and lazily page older messages back in when scrolling up to the top of the window; eliminated the duplicate `build_groups` pass per frame in `TranscriptWidget::render`; extracted `transcript_click.rs` to keep `transcript.rs` at 790 lines |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-28, Phase 9 Unit 9.30) |
| Test Suite | `cargo test --workspace` | **Pass — 317/317 `mahcode-tui` tests, all workspace tests passing** (2026-10-28, Phase 9 Unit 9.30) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-28, Phase 9 Unit 9.30) |
| Max File Size (<1000 lines) | `wc -l` script check | **Compliant** — max file `app_tests.rs` 976 / `app.rs` 959 / `tool_card.rs` 944 / `markdown.rs` 942 / `transcript.rs` 790 lines (hard cap 1,000) |
| Phase 9 Unit 9.31 | Configuration-Authoritative Model Registry | **DONE** | 100% | Made explicit `[models."provider/model-id"]` entries the sole model catalog; empty config returns no models; removed implicit `main`/provider defaults and fabricated picker models; stable provider/model IDs are validated at CLI, dispatch, compaction, and subagent ingress; TUI and web pickers render only configured API models; split input/modal tests into `app_input_tests.rs` to keep every tracked Rust file under 1,000 lines. OAuth integration remains a separate follow-up unit. |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-28, Phase 9 Unit 9.31) |
| Test Suite | `cargo test --workspace` | **Pass — 813 workspace tests, 0 failed** (2026-10-28, Phase 9 Unit 9.31) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-28, Phase 9 Unit 9.31) |
| Frontend | `npm run build` | **Pass — TypeScript and Vite production build** (2026-10-28, Phase 9 Unit 9.31) |
| Max File Size (<1000 lines) | tracked Rust `wc -l` check | **Compliant** — max tracked file `app_tests.rs` 989 lines (hard cap 1,000) |
| Phase 9 Unit 9.32 | Configured Model Routing Follow-up | **DONE** | 100% | Normalized provider/model IDs consistently for background and foreground subagents; forwarded the CLI’s resolved model ID on prompt runs; propagated the resolved model catalog/default to auto-spawned daemon children through a JSON environment value, keeping credentials out of argv. |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-28, Phase 9 Unit 9.32) |
| Test Suite | `cargo test --workspace` | **Pass — all workspace tests passing** (2026-10-28, Phase 9 Unit 9.32) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-28, Phase 9 Unit 9.32) |
| Max File Size (<1000 lines) | tracked Rust `wc -l` check | **Compliant** — verified after this unit (hard cap 1,000) |
| Phase 9 Unit 9.33 | ChatGPT Subscription Model Access | **DONE** | 100% | Added browser-based ChatGPT sign-in with PKCE, secure local credential storage and refresh, `auth login/status/logout` commands, and opt-in `chatgpt/<slug>` model routing. Daemon startup rejects non-loopback binds whenever ChatGPT models are configured, protecting subscription usage while WebSocket auth is absent. Added the subscription setup guide. |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-28, Phase 9 Unit 9.33) |
| Test Suite | `cargo test --workspace` | **Pass — all workspace tests passing** (2026-10-28, Phase 9 Unit 9.33) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-28, Phase 9 Unit 9.33) |
| Max File Size (<1000 lines) | tracked Rust `wc -l` check | **Compliant** — max tracked file `app_tests.rs` 989 lines; newly added ChatGPT modules/tests are all below cap |
| Phase 9 Unit 9.34 | Provider-Aware Subagent Model Routing | **DONE** | 100% | Routed both foreground and background child sessions using the configured provider for their explicit model ID; model lookup remains restricted to the configured catalog, and children without an explicit model inherit the parent model/provider. Added fake-provider regression tests for cross-provider foreground/background selection and parent-default inheritance. |
| Phase 9 Unit 9.35 | Workspace Instructions and Skill Discovery | **DONE** | 100% | Added prioritized `.mc`/Mahcode/OpenCode/Codex instruction, agent, and `SKILL.md` discovery; manager and child instruction fallback; exact `@skill-name` context loading; server-resolved session skills catalog; TUI suggestions showing name, description, and source path while inserting only the mention; terminal control characters are escaped. Made the CLI no-config test use an isolated home so workspace tests do not depend on user configuration. |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-28, Phase 9 Unit 9.35) |
| Test Suite | `cargo test --workspace` | **Pass — all workspace tests passing** (2026-10-28, Phase 9 Unit 9.35) |
| Linter | `cargo clippy --workspace -- -D warnings` | **Pass — zero warnings** (2026-10-28, Phase 9 Unit 9.35) |
| Max File Size (<1000 lines) | tracked Rust `wc -l` check | **Compliant** — maximum tracked Rust file is `app.rs` at 996 lines (hard cap 1,000) |
| Phase 9 Unit 9.36 | TUI Skill Picker Layout and Completion | **DONE** | 100% | Fuzzy-matched skill suggestions render a colored name and home-abbreviated source path on row one and a muted description on row two; Enter and Tab insert `@skill-name` with one trailing space. Updated project agent workflow instructions to use Codex agents and keep current product work scoped to the TUI. |
| Phase 9 Unit 9.37 | Per-Session Model Persistence and Reconnect-Safe User Messages | **DONE** | 100% | Persist selected models in session records and hydrate them on startup/switch; preserve model choices for lazily-created sessions and discard stale draft choices. Persist a prompt before model validation, retain it on failure, and ensure later prompts receive the unanswered prompt in model history. Add a stable-ID TUI outbox with FIFO replay after reconnect, persistence ACKs, and idempotent server insertion to avoid duplicate turns. |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-28, Phase 9 Unit 9.37) |
| Test Suite | `cargo test --workspace` | **Pass — all workspace tests passing** (2026-10-28, Phase 9 Unit 9.37) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-28, Phase 9 Unit 9.37) |
| Phase 9 Unit 9.38 | Scrollable Five-Entry Skill Picker | **DONE** | 100% | Limit the visible suggestion viewport to five skills while preserving full-list Up/Down navigation and scrolling the selected skill into view. |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-28, Phase 9 Unit 9.38) |
| Test Suite | `cargo test --workspace` | **Pass — 867 tests, 0 failed** (2026-10-28, Phase 9 Unit 9.38) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-28, Phase 9 Unit 9.38) |
| Phase 9 Unit 9.39 | Compact Skill Picker Popup | **DONE** | 100% | Size the popup for the number of currently displayed matches, capped at five entries, rather than reserving space for the full catalog. Preserve full-list navigation and cover the compact height in a render regression test. |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-28, Phase 9 Unit 9.39) |
| Test Suite | `cargo test --workspace` | **Pass — 868 tests, 0 failed** (2026-10-28, Phase 9 Unit 9.39) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-28, Phase 9 Unit 9.39) |
| Max File Size (<1000 lines) | tracked Rust `wc -l` check | **Compliant** — verified tracked Rust source files remain below the 1,000-line cap |
| Phase 9 Unit 9.40 | TUI Queued Messages and Safe-Boundary Steering | **DONE** | 100% | While generating, ordinary messages appear as editable/deletable queued transcript cards and are sent together as distinct user messages in one runner turn after terminal completion; `/compact` stays in the composer with a post-generation hint. Ctrl+Enter sends a stable-ID steer input, visibly marks it as steering, and only acknowledges after the runner records it at a safe model/tool boundary and the server persists it. Rejected or late inputs fall back to the editable queue bound to their originating session; returning to that session restores its queued transcript. The client lets Cancel bypass a steer awaiting persistence while retaining FIFO replay for later durable commands. Server skill context resolves mentions across all messages in a batch and for steer input. Queue handoff occurs once after runner cleanup from the final Idle/ErrorOccurred event; early model-resolution failures use the same terminal error path. |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-28, Phase 9 Unit 9.40) |
| Test Suite | `cargo test --workspace --quiet` | **Pass — 880 tests, 0 failed** (2026-10-28, Phase 9 Unit 9.40; includes reconnect, persistence-before-ack, batch skill context, and session-bound fallback regressions) |
| Linter | `cargo clippy --workspace -- -D warnings` | **Pass — zero warnings** (2026-10-28, Phase 9 Unit 9.40) |
| Max File Size (≤1000 lines) | all Rust files excluding `target/`, `wc -l` check | **Compliant** — maximum file `app_tests.rs` is 1,000 lines; all other Rust files are below the cap. `handle_server_message` was moved to `app_events.rs` to keep `app.rs` within the limit. |
| Phase 9 Unit 9.41 | TUI System Clipboard Selection and Paste | **DONE** | 100% | Added mouse drag selection over the visible transcript with a rendered-cell snapshot, selection highlighting, and copy-on-mouse-up feedback. The renderer restores the full snapshot during a drag so streaming cannot shift the copied content; selection highlight and snapshot clear on release after text is captured for copy. Preserved transcript click/scroll behavior, normalized wide-glyph continuation cells, and kept runtime selection out of cloned app state. Added `pbpaste`, `wl-paste`/`xclip`, and PowerShell clipboard reads; Ctrl/Cmd+V and Ctrl+Shift+V fallback while bracketed paste remains supported, with paired-event deduplication and modal/subagent input guards. Ctrl+Shift+C reaches the TUI copy shortcut while plain Ctrl+C still quits. |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-28, Phase 9 Unit 9.41) |
| Test Suite | `cargo test --workspace --quiet` | **Pass — 891 tests, 0 failed** (2026-10-28, Phase 9 Unit 9.41) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-28, Phase 9 Unit 9.41) |
| Max File Size (≤1000 lines) | all Rust files excluding `target/`, `wc -l` check | **Compliant** — maximum file `app_tests.rs` is 1,000 lines; all other Rust files are below the cap. |
| Phase 9 Unit 9.42 | MCP Interoperability, Durable Subagent Reports, Prompt Catalog, and TUI Questions | **DONE** | 100% | Discover configured Codex, OpenCode, and Claude Code MCP servers; live-verify the user Codex node_repl discovery and tool call in the TUI test project; call tools over stdio and Streamable HTTP with per-server connection reuse and redacted status reporting. Gate project-local MCP configs behind user-level `mahcode mcp trust` / `untrust` decisions and prevent untrusted entries shadowing global entries. Persist background subagent reports and deliver them once to the parent conversation on completion/reconnect. Consolidate built-in manager, subagent, compaction, and overseer prompts in `mahcode-agent/src/system_prompts.rs`. Add structured question choices with recommendation/description, free-form answer, Tab preview, Enter submission, original-call completion, and same-turn continuation. See `docs/mcp-interoperability.md` for config sources and unsupported transports/features. |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-29, Phase 9 Unit 9.42) |
| Test Suite | `cargo test --workspace` | **Pass — all workspace tests passing** (2026-10-29, Phase 9 Unit 9.42; one assertion capitalization mismatch corrected and rerun) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-29, Phase 9 Unit 9.42) |
| Max File Size (≤1000 lines) | all Rust files excluding `target/`, `wc -l` check | **Compliant** — maximum Rust file `app_modal.rs` is 997 lines; all Rust files remain below 1,000 lines. |
| Phase 9 Unit 9.44 | TUI Modal Polish and Subagent Return Contract | **DONE** | 100% | Fixed structured-question write-in focus/caret and compact preview rendering; simplified model/session picker sizing, frame, surface, and blinking search caret. Kept child session events in the inspectable subagent view; foreground final assistant output returns through the parent tool result, background results remain persisted for the parent’s next context, and completion events no longer repeat report payloads into the parent transcript. Added a shared prompt contract explaining that the child’s final assistant response is its returned result (no separate finish tool). Added `docs/backlog.md` entry for project-scoped agent authoring guidance, `.mc/agents` creation, and configured model validation. GitHub issue creation was unavailable because the configured `origin` repository resolves as “Repository not found.” |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-29, Phase 9 Unit 9.44) |
| Test Suite | `cargo test --workspace --quiet` | **Pass — 940 tests, 0 failed** (2026-10-29, Phase 9 Unit 9.44) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-29, Phase 9 Unit 9.44; one stale test import removed) |
| Max File Size (≤1000 lines) | all Rust files excluding `target/`, `wc -l` check | **Compliant** — largest tracked Rust file `crates/mahcode-cli/src/handlers.rs` is 991 lines. |
| Phase 9 Unit 9.45 | On-Demand Bundled Skills | **DONE** | 100% | Added a generic `skill` tool for listing skill metadata and loading instructions by exact name. Registered it for manager and child agents. Bundled `agent-authoring` as a normal `SKILL.md` resource; skill bodies stay out of the base system prompt and load only when selected. Added bounded UTF-8-safe loading, exact registry-name lookup, project/global discovery precedence, and tool tests. Documented the tool and backlog delivery. |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-29, Phase 9 Unit 9.45) |
| Test Suite | `cargo test --workspace --quiet` | **Pass — 943 tests, 0 failed** (2026-10-29, Phase 9 Unit 9.45) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-29, Phase 9 Unit 9.45) |
| Max File Size (≤1000 lines) | all Rust files excluding `target/`, `wc -l` check | **Compliant** — largest tracked Rust file `crates/mahcode-cli/src/handlers.rs` is 991 lines. |
| Phase 9 Unit 9.46 | Searchable Agent Profile Discovery | **DONE** | 100% | Added the `agents` tool to list and search profile metadata by exact, substring, and typo-tolerant fuzzy matches without exposing prompt bodies. Discovery now covers project `.mc`, `.mahcode`, `.codex`, Mahcode/Codex global roots, and OpenCode profiles, including Codex `config_file` references relative to their config. Search and spawn refresh from disk; unknown named agents fail unless an explicit nonempty `system_prompt` opts into ad-hoc execution. Manager/child tools and concise manager prompt guidance now direct skill/user agent references through lookup first. |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-29, Phase 9 Unit 9.46) |
| Test Suite | `cargo test --workspace --quiet` | **Pass — all workspace tests passing** (2026-10-29, Phase 9 Unit 9.46) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-29, Phase 9 Unit 9.46) |
| Formatting & File Size | targeted `rustfmt --check`, all Rust files excluding `target/` | **Pass** — changed Rust files are formatted; largest Rust file is 996 lines. Workspace-wide format check reports pre-existing formatting differences in unrelated files. |
| Phase 9 Unit 9.47 | Claude Agent Profiles and Compact Tool Cards | **DONE** | 100% | Discover portable Claude Code profiles recursively from project `.claude/agents/` and user `~/.claude/agents/`; map supported Claude tool names, apply allow/deny lists against parent tools, fail closed on unknown tools, and document supported formats/scope/model limits in the embedded `agent-authoring` skill. Render todo/read/write tool calls as compact single-line cards with click-to-expand details where appropriate; keep successful writes content-free, expose failed write diagnostics, honor initial todo statuses, and share each session's in-memory todo store across turns. |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-29, Phase 9 Unit 9.47) |
| Test Suite | `cargo test --workspace` | **Pass — all workspace tests passing** (2026-10-29, Phase 9 Unit 9.47) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-29, Phase 9 Unit 9.47) |
| Formatting & File Size | targeted formatting, `git diff --check`, all Rust files excluding `target/` | **Pass** — changed Rust files formatted; largest Rust file is 996 lines. |
| Phase 9 Unit 9.48 | Distinct On-Demand Agent and Skill Authoring | **DONE** | 100% | Route agent-profile requests to the separate `agent-authoring` skill and Mahcode skill requests to `skill-authoring`. Agent creation now writes and validates a project-local profile without performing its described task unless the user explicitly requests a run/test. Bundle `skill-authoring` independently with `.mc/skills/<name>/SKILL.md` and matching-frontmatter guidance. Refresh manager/child skill discovery per request so a new skill can be listed and loaded in the same turn. |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-29, Phase 9 Unit 9.48) |
| Test Suite | `cargo test --workspace --quiet` | **Pass — all workspace tests passing** (2026-10-29, Phase 9 Unit 9.48) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-29, Phase 9 Unit 9.48) |
| Formatting & File Size | targeted `rustfmt --check`, `git diff --check`, all Rust files excluding `target/` | **Pass** — changed Rust files formatted; largest Rust file remains below 1,000 lines. |
| Phase 9 Unit 9.43 | TUI Question, Transcript, Provider Retry, and Markdown Polish | **DONE** | 100% | Anchor structured questions over the composer and append submitted answers to the transcript; show provider/model in the composer; show tool output previews with click-to-expand; restyle fenced code blocks with a slim accent and no framed background; retry transient provider errors with configurable retries and an orange countdown while preserving persisted messages. |
| Compilation | `cargo check --workspace` | **Pass** (2026-10-29, Phase 9 Unit 9.43) |
| Test Suite | `cargo test --workspace` | **Pass — 935 tests, 0 failed** (2026-10-29, Phase 9 Unit 9.43) |
| Linter | `cargo clippy --workspace --all-targets -- -D warnings` | **Pass — zero warnings** (2026-10-29, Phase 9 Unit 9.43) |
| Formatting & File Size | targeted rustfmt check, `git diff --check`, all Rust files | **Pass** — changed files formatted; largest Rust file is 991 lines. |

---

## 5. Architectural Decision Log

- **ADR-001: Abandon Swarm Protocol in Favor of Subagents.**  
  *Context:* J-Code implemented a peer gossip swarm with complex DAGs and communication channels that proved unstable and confusing for models.  
  *Decision:* Adopt OpenCode's hierarchical session model where the main chat spawns isolated child subagent sessions via the `subagent` tool.

- **ADR-002: File Length Cap & Test Separation.**  
  *Context:* J-Code suffered from 3,000+ line monoliths (`ui.rs`, `ui_input.rs`, `todo.rs`) which overwhelmed LLM context windows and prevented efficient agent code editing.  
  *Decision:* Enforce a strict 1,000-line hard cap per file. Keep code modular where it makes logical and architectural sense, avoiding arbitrary micro-splitting of cohesive files under the cap. Require unit tests to live in separate sibling test files (`*_tests.rs` or `tests/`).

- **ADR-003: 1:1 Parity with OpenCode Tooling.**  
  *Context:* Custom tool schemas confuse standard coding models.  
  *Decision:* Copy OpenCode's exact parameter names, schemas, and return conventions (`read`, `edit`, `write`, `patch`, `shell`, `grep`, `glob`, `todo`, `subagent`).

- **ADR-004: Client-Server Daemon Architecture with Auto-Spawn.**  
  *Context:* The agent harness needs to support CLI, TUI, and future Web or mobile clients interacting with long-running sessions and background subagents.  
  *Decision:* Implement `mahcode-server` as an Axum-powered background daemon exposing an HTTP/WebSocket API. When `mahcode` is invoked from the terminal, it checks daemon health; if absent, it displays `Launching mahcode daemon...`, starts the server, and immediately connects the TUI client.

- **ADR-005: First-Class Lifecycle Hooks and Autonomous Watchdog ("Slap") Architecture.**  
  *Context:* Autonomous agents can stall, loop, drift from the plan in `STATE.md`, or encounter silent failures. J-Code attempted an ad-hoc watchdog in the TUI (`slap.rs`), but mixing watchdog logic with TUI state caused fragility.  
  *Decision:* Embed a decoupled `HookRegistry` directly into `mahcode-core` and the `SessionRunner` loop. Hook events cover `TurnStart`, `TurnEnd`, `AgentInterrupted`, `AgentTimedOut`, `AgentError`, `PreTool` (gating), `PostTool` (feedback), and `WatchdogTick` (periodic ticker). Hooks return actionable decisions (`Pass`, `BlockTool`, `InjectMessage`, `Slap`), allowing background watchers to steer or slap the manager back on track cleanly.

- **ADR-006: Centralized SQLite Database Strategy.**  
  *Context:* J-Code split state across multiple ad-hoc SQLite files and hundreds of loose disk files. Per-project databases dirty repositories and prevent unified multi-project session management.  
  *Decision:* Follow OpenCode's architecture using a single, centralized SQLite database (`~/.local/share/mahcode/mahcode.db`) with WAL mode enabled. The `projects` and `sessions` tables map workspaces cleanly while keeping target project git repos pristine.

- **ADR-007: Embedded MCP Debugging Server.**  
  *Context:* When autonomous agents fail or drift in complex long-running tasks, developers or external supervisor agents need immediate, low-friction visibility and intervention tools.  
  *Decision:* Embed a native MCP server inside `mahcode-server` (available via stdio `mahcode mcp` and HTTP `/mcp`). Expose live transcript resources and administrative tools (`debug_inspect_session`, `debug_inject_message`, `debug_cancel_subagent`) to enable instant live debugging from external tools (Cursor, Claude Desktop, Antigravity).

- **ADR-008: Checkpoint-Based Context Compaction with Precomputation.**  
  *Context:* Naive truncation loses critical decisions and file state, while unbounded conversations crash provider token limits.  
  *Decision:* Implement OpenCode's structured checkpoint model: summarize older turns into a `<conversation-checkpoint>` adhering to strict template sections (Objective, Requirements, Decisions, Work State, Important Context), while preserving a verbatim tail of recent messages. Trigger precomputation in the background at 85% context usage to eliminate user-perceived latency.

- **ADR-009: Headless Daemon + Web UI First, TUI Client Second.**  
  *Context:* OpenCode's visual fidelity (precise padding, smooth streaming markdown, collapsible tool cards, view-only subagent drawer) is essential. Terminal grid limitations (Ratatui character cells) make early UI experimentation slow and prone to layout bugs.  
  *Decision:* Build the pure Rust backend engine (`mahcode-core`, `mahcode-tools`, `mahcode-provider`, `mahcode-agent`, `mahcode-server`) first, then build a modern, high-polish Web UI (`frontend/`) served directly by the daemon. Once the core engine and subagent inspection are validated, implement the `mahcode-tui` terminal client over the same WebSocket protocol.

- **ADR-010: Specialized Subagent Delegation with WireLLM & Atomic Commit-Push.**  
  *Context:* Token conservation on Gemini 3.8 Flash is essential. Writing thousands of lines directly in the manager chat burns context and limits longevity.  
  *Decision:* Establish a dedicated subagent team in `.opencode/agent/` (`rust-coder`, `rust-build-resolver`, `rust-reviewer`, `rust-idiomatic-reviewer`, `rust-tdd-guide`, `frontend-coder`, `frontend-reviewer`, `planner`, `plan-critic`, `security-reviewer`, `verifier`) backed by `wirellm/main`. The Manager solely plans and coordinates using Gemini, while code generation is delegated to `rust-coder`. After each completed unit, gates are checked, `STATE.md` is updated, and changes are committed and pushed immediately to GitHub.


## 2026-10-29 — Question sheet alignment

- Fixed the structured question sheet to align its left rail with the transcript's one-column inset instead of centering it several columns to the right. The sheet now spans the available terminal width with matching side margins.
- Updated the modal geometry regression assertion for a non-zero terminal origin.
- Skill architecture confirmation: the `skill` tool already supports listing and case-insensitive name/description search, plus on-demand exact-name loading. The bundled `agent-authoring` instructions remain in Markdown and are not injected wholesale into the base prompt; the current build embeds that resource with `include_str!`. Agent discovery itself remains a separate registry/tool concern.

## 2026-10-29 — Compact tool activity and local agent authoring

- Completed file reads now collapse to a muted `→ Explored: 1 read` transcript row; expanding the card reveals its path and content. Skill calls use a compact muted `skill · <action> · <name>` row, with arguments and output available on expansion.
- Clarified agent authoring: Mahcode local profiles must be created under the active project’s `.mc/agents/`; `.mahcode/agents/` remains discovery-only for compatibility. The authoring instructions require successful write and read-back verification before reporting the exact path as created.
- Verification: `cargo check -p mahcode-tui`, workspace formatting check, and `git diff --check` passed. Release and debug builds succeeded; the CLI was installed and the daemon restarted healthy. Full workspace tests were not run.

## 2026-10-29 — Compact agent discovery and glob cards

- Agent discovery calls now use the same compact, dimmed activity style as skill loads; expanding a card reveals the arguments and results. Agent search supports either fuzzy `query` or canonical-name glob `pattern`, with validation, deterministic ordering, and a 50-result cap. Filesystem `glob` calls also show a compact pattern summary and retain expandable details.
- Clarified the runtime `spawn_agent.tools` schema and agent-authoring guidance: runtime calls require an array of tool-name strings (or omit the field), while agent profile frontmatter may use its documented list or comma-separated form.
- Verification: workspace `cargo check`, workspace Clippy with warnings denied, `cargo fmt --all`, and `git diff --check` passed. `tool_card.rs` is 979 lines. Tests were not run.

## 2026-10-29 — Composer, session defaults, and Markdown styling

- The message composer wraps long typed input and grows with it, bounded by the available terminal height. Large pasted payloads remain intact in the submitted message while the composer displays an orange `[Pasted ~N lines]` token; editing within a collapsed paste reveals its source text and keeps the caret aligned.
- New empty sessions now start idle, and `/new` carries forward the selected model instead of returning to the configured default. Markdown inline code is green and unordered list markers use orange hyphens.
- Verification: workspace `cargo check`, workspace Clippy with warnings denied, targeted `rustfmt`, `git diff --check`, and release build passed. Tests were not run. Installed the release CLI at `/Users/nc/.cargo/bin/mahcode` (the `/Users/nc/.bin/mc` symlink resolves there), restarted the daemon, and confirmed `/api/health` reports `ok`.

## 2026-10-29 — Image paste previews and readable tool errors

- The composer displays a pasted single image URL or local image path as an orange `[Image N]` token while retaining the exact original text for submission. This is a text reference only; image bytes are not attached to provider requests.
- `read` and `glob` schemas now explicitly require workspace-relative paths and direct installed-skill discovery/loading to the `skill` tool. Boundary rejections remain enforced. File read/write errors render in danger styling, wrap to the card width, and remain visible while collapsed, with full diagnostics available on expansion.
- Investigated the reported failure in `~/.local/share/mahcode/mahcode.db`: `glob` and `read` both rejected `/Users/nc/.codex/skills/typescript-review` because it is outside `/Users/nc/work/testproject`. The daemon log was empty; persisted tool-call records provided the error details.
- Verification: workspace `cargo check`, workspace Clippy with warnings denied, targeted `rustfmt`, `git diff --check`, and release build passed. Existing tool metadata assertions were updated but tests were not run. Installed the release CLI at `/Users/nc/.cargo/bin/mahcode` (the `/Users/nc/.bin/mc` symlink resolves there), restarted the daemon, and confirmed `/api/health` reports `ok`.

## 2026-10-29 — Tool error fold-back affordance

- Error cards now show a clear `click to expand` hint while collapsed and `click to collapse` while expanded, including short diagnostics. Tool errors remain clickable when no diagnostic output is present.
- Verification: targeted `cargo check -p mahcode-tui`, `rustfmt`, and `git diff --check` passed. No tests were run.

## 2026-10-29 — Hide collapsed tool error bodies

- Collapsed error cards now show only their compact header/status, matching skill cards. Clicking the header expands the card to show the full wrapped diagnostic and a collapse hint.
- Verification: targeted `cargo check -p mahcode-tui`, `rustfmt`, and `git diff --check` passed. No tests were run.

## 2026-10-30 — Collapse question tool cards

- Question calls now render as compact transcript cards: the question payload and options are hidden while collapsed and appear with output when expanded. Clicking the header toggles the card even before a response arrives.
- Verification: targeted `cargo check -p mahcode-tui`, `rustfmt`, and `git diff --check` passed. No tests were run.

## 2026-10-30 — Discover OpenCode free models

- Added a bounded refresh of OpenCode's public zero-cost chat model catalog and expose eligible models as `opencode/<id>` in Mahcode's shared model list. The existing OpenAI-compatible provider sends the discovered model ID, OpenCode client identity, and session affinity headers; no separate OpenCode adapter was added.
- Catalog entries are restricted to the expected HTTPS inference origin and chat endpoint. Refresh failures keep the last known catalog, and CLI startup reports when an older daemon needs a restart. Explicit `--model opencode/<id>` remains invocation-only and does not change the saved default.
- Verification: `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, targeted `rustfmt`, and `git diff --check` passed. Tests were not run. Installed the release CLI at `/Users/nc/.cargo/bin/mahcode`; restarted the local daemon and confirmed health plus eight discovered OpenCode models.

- Final verification for the integration: `cargo check --workspace`, `cargo test --workspace` (378 passed), `cargo clippy --workspace --all-targets -- -D warnings`, and `git diff --check` passed. Added coverage for multiline composer wrapping and layout growth. Branch audit found no omitted local work: the clipboard and queue/steer branches are already ancestors of `main`; the only additional two-commit work was the OpenCode model/retry branch now included in this merge. Mainline popup alignment and compact composer changes were already present in the merged history.

## 2026-10-30 — Mainline merge, regression checks, and local install

- Integrated the two OpenCode model-discovery/retry commits into `main`. Branch audit confirmed `codex/mcp-interoperability`, `codex/tui-clipboard`, and `codex/tui-queue-steer` are also ancestors of `main`; no local branch commits were omitted. This repository uses `main`; there is no `master` branch.
- Added regression coverage for multiline composer wrapping and dynamic composer height. Updated stale assertions for current project-scoped sessions, idle session creation, compact read cards, markdown list markers, and path-boundary errors.
- Verification: `cargo check --workspace`, `cargo test --workspace` (378 passed), `cargo clippy --workspace --all-targets -- -D warnings`, `git diff --check`, and the Rust line-count check (all files below 1,000 lines) passed.
- Installed the release CLI at `/Users/nc/.cargo/bin/mahcode`, restarted the daemon on `127.0.0.1:4040`, and confirmed `/api/health` returns `ok`. The `mahcode` SSH identity is configured only in this repository's `.git/config`.

## 2026-10-30 — Composer, queued transcript, picker, and startup regressions

- Added a right inset to the composer. Large pasted text and image badges now stay compact while navigating; editing within a badge reveals its source text. Cmd+Backspace clears the full draft.
- Transcript appends now insert new live output before queued cards, so queued messages stay at the bottom of the transcript. Model/session search carets use a high-contrast foreground on their cyan background.
- Strengthened startup coverage: a newer session in another project must not displace the most recent session for the current working directory. The project-scoped resolver already implements this behavior.
- Verification: `cargo check --workspace`, `cargo test --workspace` (including 382 `mahcode-tui` tests), `cargo clippy --workspace --all-targets -- -D warnings`, changed-file `rustfmt --check`, `git diff --check`, and Rust file line-cap check passed. Workspace-wide `cargo fmt --check` reports pre-existing formatting differences outside this change; only touched Rust files were formatted.

## 2026-10-30 — Filesystem permission requests and default `.env` protection

- Added a host permission coordinator for filesystem tools. Access outside the active project pauses the exact tool call until the user allows once, allows the suggested directory for that read/write capability, or denies it. Saved grants live in the project-local `.mc/permissions.local.toml`; the file is initialized on the first permission request with schema version 1 and `.env` listed as protected.
- Reads and writes targeting the exact `.env` basename require a decision even inside the workspace. Broad directory grants do not bypass `.env`; an explicit saved approval for that exact file is scoped to read or write separately. Recursive grep asks before reading `.env` candidates. Permission prompts omit tool arguments, are routed to the parent UI for child-agent calls, replay after reconnect, and are cancelled with the pending operation.
- Verification: workspace `cargo check`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `git diff --check`, and tracked Rust file line-cap check passed.

## 2026-10-30 — Unified tool cards and picker frame alignment

- Tool calls now share a compact, dimmed one-line summary with a green success dot or red failure dot. Expanding reveals the full call arguments and output; long shell commands wrap, reads expose options such as offset/limit, edit and patch calls retain their diff while showing the real result/error, and write payloads stay hidden.
- Model and session picker border cells now use the same surface background as the panel, preventing the frame from appearing detached. Added a wide-terminal render regression covering picker switches and resizes.
- Verification: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, targeted rustfmt, and `git diff --check` passed. Workspace-wide `cargo fmt --all -- --check` still reports pre-existing formatting differences outside the changed files.

## 2026-10-30 — Remove runner limits and mute successful tool dots

- Removed the runner's internal 50-step-per-turn failure limit and the production 1,000,000-token context cap. Turns now continue until completion, a user cancellation, a question handoff, or a provider/tool error; context is sent without an application-imposed token ceiling. Added a regression that completes 51 tool cycles and then returns a final answer.
- Completed tool-card dots now use a separate muted green; failures remain red, running dots retain the accent color, and other success styling is unchanged.
- Corrected the pending workspace `getrandom` 0.2 dependency declaration to remove an unsupported feature flag.
- Verification: `cargo check --workspace`, `cargo test --workspace` (395 TUI tests and the 51-cycle agent regression included), `cargo clippy --workspace --all-targets -- -D warnings`, changed-file Rust 2024 formatting, `git diff --check`, and Rust line-count check passed on `main` with the completed integration.

## 2026-10-30 — Finish OpenCode free-model inference integration

- OpenCode free models continue through the existing `OpenAiProvider`; provider resolution selects a validated discovered catalog entry and delegates compatibility identity to the provider config builder. The resolver does not hardcode OpenCode header names or claim OpenCode's client identity.
- OpenCode-compatible requests identify the client as `mahcode` and send `x-opencode-session` only for discovered catalog models. Ordinary provider requests do not receive these headers.
- Persisted per-conversation inference IDs use OpenCode's native `ses_` plus 26-character format, remain stable after database reopen, and are backfilled only for legacy sessions missing the value. Session API serialization omits this internal routing metadata.
- Verification: `cargo check --workspace`, `cargo test --workspace` (including 452 focused tests and 395 TUI tests), `cargo clippy --workspace --all-targets -- -D warnings`, reviewer audit, changed-file Rust 2024 formatting, `git diff --check`, and Rust line-count check passed. Live OpenCode inference was not exercised.

## 2026-10-31 — Managed DonSeTch web search integration

- Added a private, checksum-pinned DonSeTch 4.10.3 binary installer and long-lived MCP subprocess. Installation runs in the background under Mahcode's data directory; it is disabled when the unauthenticated daemon binds beyond loopback. Mahcode exposes native `web_search`, `web_fetch`, `web_crawl`, and `web_screenshot` tools plus `/api/web/*` endpoints and a Web search/open-page view.
- Preserved provider health, degraded-search warnings, partial fetch state, source metadata, and screenshot bytes outside model-facing text. Added URL, result, output, and page caps. Fixed the search adapter to send DonSeTch's `max_results` field, normalize crawl resume/fetch metadata, and preserve unresolved fetch status. The page reader handles stale requests and previews screenshots; provider errors tell users to restart the daemon to retry.
- Live smoke on an isolated data directory installed and reported DonSeTch 4.10.3 ready. `/api/web/search` for “Go language best practices” returned five results and accurately reported degraded retrieval; fetch returned Effective Go content with continuation state; crawl retained partial pages and a resume token; screenshot returned a valid PNG. The temporary daemon was stopped afterward.
- Verification: `cargo check --workspace`, `cargo test --workspace` (1,047 passed), `cargo clippy --workspace -- -D warnings`, changed-Rust-file Rust 2024 formatting, `git diff --check`, Rust line-cap check, frontend `npm run build`, and `npm run lint` passed. Workspace-wide `cargo fmt --all -- --check` still reports existing formatting differences outside this change.

## 2026-10-31 — Web research guidance in manager prompt

- Updated the manager system prompt to use web search and page reading for current-information and research requests, cite sources actually read, distinguish sourced facts from inference, treat page content as untrusted, and report provider failures or degraded results only after trying the tools. Clarified that screenshot images are UI/API-only and not model-visible.
- Added a focused manager-prompt regression test. Verification: `cargo check --workspace`, `cargo test --workspace` (1,048 passed), `cargo clippy --workspace -- -D warnings`, changed-file Rust formatting, `git diff --check`, and Rust line-cap check passed.
- Rebuilt and reinstalled from this checkout, then launched the installed `mahcode serve --port 4040 --host 127.0.0.1` process locally; verified the binary includes the new prompt text, `/api/health` returns `ok`, and `/api/web/status` reports DonSeTch 4.10.3 ready.

## 2026-10-31 — Keep managed DonSeTch browser headless

- Set `DONSETCH_BROWSER_BACKEND=headless` only on the managed DonSeTch subprocess, preventing visible Chrome windows on desktop hosts and making server behavior consistent when no GUI display exists.
- Verification: workspace check, 1,048 workspace tests, clippy, changed-file Rust formatting, `git diff --check`, and Rust line-cap check passed. Rebuilt and relaunched the installed daemon locally; confirmed the child process environment contains the headless setting, `/api/health` and provider status are healthy, and `/api/web/screenshot` still returns a valid PNG without a visible browser window.
- Linux builds need a compatible system Chromium/Chrome for rendered screenshots and browser escalation; ordinary HTTP search/fetch do not need a GUI browser. The DonSeTch v4.10.3 release notes document Linux glibc >= 2.35 for prebuilt binaries.

## 2026-10-31 — Refresh TUI skills after agent turns

- The TUI now requests a skill-catalog refresh in a background worker after the active session's `TurnCompleted` event. It keeps the currently loaded skill list responsive while fetching; the new list is applied only if the same session is still active. Session-switch refreshes use the same worker, and queued requests coalesce to the newest session.
- Agent profiles continue to be discovered dynamically when resolving a named agent, so a newly created profile can be used by a subsequent task without restarting the daemon or TUI.
- Verification: `cargo check --workspace`, `cargo test --workspace` (1,050 passed), `cargo clippy --workspace -- -D warnings`, new-module Rust formatting, `git diff --check`, and Rust line-cap check passed. `handlers.rs` has existing `rustfmt --check` differences in its legacy event loop; no unrelated formatting was applied.

## 2026-10-31 — Project-grouped session navigation

- Added a 28-column left sidebar grouping top-level sessions by project path, with per-session running indicators, search, keyboard/mouse switching, and a Ctrl+B hide/show toggle. The existing `/sessions` searchable modal remains available; composer width and question/modal geometry continue to use the full terminal frame.
- Delete and Cmd+Backspace act only while the visible session list has focus. Confirmation defaults to Yes; running sessions are rejected atomically by the server. Deleting the active session selects the most recently updated remaining session in its project or clears the active view. Session navigation preserves other sessions' queued messages and clears old streaming state; terminal control characters in sidebar labels are sanitized.
- Verification: workspace `cargo check`, `cargo test --workspace` (1,073 passed), `cargo clippy --workspace -- -D warnings`, frontend production build and lint, `git diff --check`, changed Rust formatting checks, and Rust line-cap check passed. Independent UI and security reviews completed with no remaining blockers.

## 2026-10-31 — Align session sidebar and chat columns

- Extended the Sessions sidebar from below the shared header to the terminal bottom. The chat transcript, composer, and status stay in the right column; composer text now aligns with user-message text, and its wrapping follows the available Chat width. Question and session-search modals remain full-frame.
- Fixed stale running indicators by reconciling the session catalog in the background while sessions are running and marking runs interrupted by a daemon restart as faulted. A monotonic status-event revision prevents an older background refresh from overwriting newer WebSocket state. Delete shortcuts now resolve the highlighted session and accept Cmd+Backspace or Ctrl+Backspace while the list is focused; the existing confirmation defaults to Yes.
- Verification: `cargo check --workspace`, `cargo test --workspace` (all tests passed), `cargo clippy --workspace -- -D warnings`, changed Rust-file formatting, `git diff --check`, source Rust line-cap check (largest source file: 999 lines), and independent UI review passed.

## 2026-10-31 — Refine Chat and session panel geometry

- Added a muted-gray Chat frame that shares the Sessions panel's top and bottom edges. Transcript, composer, drawer, and status now use the framed inner geometry; user-message rails align with the composer accent and share its text inset. The Sessions outline remains muted during focus.
- Focused session-list deletion now accepts Delete and Backspace across terminal key encodings, including unmodified Backspace, without intercepting composer Backspace when list focus is off.
- Verification: `cargo check --workspace`, `cargo test --workspace` (all tests passed; TUI 421/421), `cargo clippy --workspace -- -D warnings`, changed Rust-file formatting, `git diff --check`, source Rust line-cap check (largest file: 1,000 lines), and independent code review passed.

## 2026-10-31 — Align transcript and composer rails

- The Chat frame's left edge now aligns with the magenta user-message rail and composer accent. Transcript and composer text share an origin and wrap width, and a blank content row separates the Chat title from the transcript.
- Added render and layout regressions for the shared rails, text baseline, top breathing row, and wrapping width. Existing full-frame modal behavior remains covered.
- Verification: `cargo check --workspace`, `cargo test --workspace` (all tests passed; TUI 422/422), `cargo clippy --workspace -- -D warnings`, changed Rust formatting, `git diff --check`, and source Rust line-cap check (largest file: 999 lines) passed.

## 2026-10-31 — Keep transcript cards inside the Chat frame

- Framed transcript rendering now stays inside the Chat content rectangle instead of widening over the outer frame. User-message rails and composer accents align at the Chat inner edge; content text and wrapping remain aligned. The composer row calculation accounts for the input border and padding.
- Added render regressions asserting that transcript rendering leaves Sessions and the outer Chat border unchanged, the magenta rail/composer accent share the inner edge, and the title spacer and text baseline remain correct.
- Verification: `cargo check --workspace`, `cargo test --workspace` (all tests passed; TUI 423/423), `cargo clippy --workspace -- -D warnings`, changed Rust formatting, `git diff --check`, independent code review, and source Rust line-cap check (largest file: 999 lines) passed.

## 2026-10-31 — Align transcript content and click wrapping

- Assistant, system, and Overseer transcript text now shares the same left inset and right breathing room as user-card text and the composer. The magenta rail and composer accent stay aligned at Chat's inner edge, and transcript text no longer sits flush against the frame.
- Click-to-expand row reconstruction now uses the same transcript wrapping width as rendering, so wrapped assistant content does not shift tool click targets.
- Verification: `cargo check --workspace`, `cargo test --workspace` (all tests passed; TUI 424/424), `cargo clippy --workspace -- -D warnings`, changed Rust formatting, `git diff --check`, independent review, and source Rust line-cap check (largest file: 999 lines) passed.

## 2026-11-01 — Recover completed subagents, session deletion, and usage telemetry

- Persisted background subagent completion reports and reconcile them into the existing transcript after session switches, including the spawn-before-history race. Reconciliation updates or synthesizes the durable card without restarting the child runner, re-subscribing, replacing live transcript content, or losing custom agent names.
- Made focused-session deletion reachable from an empty composer with Delete/Backspace and terminal Cmd/Ctrl encodings while preserving normal text editing and queued-message cancellation. Reduced excess left inset, sped up the subagent snake animation, and kept the transcript and composer aligned.
- Fixed usage snapshots being double-counted and corrected Anthropic nested `message.usage` parsing, including cached input in total prompt tokens. The usage panel no longer estimates prices; it distinguishes cumulative session totals from current prompt occupancy, uses provider context metadata, falls back to a 1M context window when metadata is absent, and leaves usage unavailable when the provider reports none.
- Verification: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, formatting checks for 46 changed Rust files, `git diff --check`, Rust source line-cap check (226 files; maximum 1,000 lines), plus independent subagent recovery, token accounting, and UI geometry reviews passed. One first test run exposed a mock fixture that no longer stalled after usage became optional; its fixture was corrected and the full workspace suite passed on rerun.

## 2026-11-01 — Increase subagent snake visibility

- Expanded the active subagent border animation to a five-cell bright head with an eight-cell contrasting tail, and advanced the perimeter every 12 ms so the snake moves multiple cells per TUI redraw.
- Added deterministic rendering checks for animation timing and visible head/tail length.
- Verification: focused TUI subagent tests (18 passed), `cargo check --workspace`, `cargo test --workspace` (452 TUI tests passed), `cargo clippy --workspace -- -D warnings`, and Rust formatting checks passed.

## 2026-11-01 — Restore background subagent details and context usage

- Persist child-session metadata and effective model before a background agent starts, then save its full conversation, tool outputs, and token usage transactionally at completion. WebSocket subscriptions rebuild descendant routing from stored sessions after reconnect or navigation.
- Child detail panels asynchronously load persisted messages and model metadata, refresh after completion, and reject stale responses when the user changes parent, child, or request generation. Both live completion events and durable completion-report reconciliation finalize any streamed assistant/tool card before hydration, preserving live counters until authoritative history is ready.
- Show each child’s current prompt context against its own model’s context window and its cumulative token use. Fall back to 1M only when the child model has no context metadata. The faster, larger snake indicator is recorded in the preceding entry.
- Verification: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, formatting checks for changed Rust files, `git diff --check`, source line-cap check (largest changed file: 994 lines), and independent child recovery review passed. Missed live events cannot be replayed until a running child completes; completed history is durable and recoverable.

## 2026-11-01 — Persist spawn_agent child history and show task previews

- Wired the `spawn_agent` tool through the same database persistence sink as `subagent`. Child metadata and the initial task are saved before the child starts, allowing the child session API and inspector to load immediately; completed transcripts retain tool history and deduplicate the initial prompt.
- Expanded the custom subagent transcript card to show up to 300 characters of the initial task, wrapped by terminal-cell width. Adjusted the animated perimeter for the expanded card and added narrow/wide buffer checks that verify borders remain inside the assigned column.
- Verification: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, focused spawn-agent/prompt persistence/card wrapping tests, changed-file Rust formatting, `git diff --check`, and Rust source line-cap check passed. Independent implementation and geometry reviews found no actionable issues. Existing children created before this fix without persisted session records cannot be reconstructed retroactively.

## 2026-11-01 — Route subagent cards to their persisted child session

- Fixed child inspector 404s caused by an unlinked rendered transcript copy: recording `SubagentSpawned` now refreshes the pending transcript after attaching the persisted child ID. Transcript click events carry that exact ID, and mouse routing no longer guesses by card ordinal or fabricates a random child session.
- Added regression coverage for the pending/rendered card link, card click routing when child-list position differs from transcript order, and legacy cards without child IDs. Split click tests into a sibling module to keep Rust source files at or below 1,000 lines.
- Verification: `cargo check --workspace`, `cargo test --workspace` (TUI 472 passed), `cargo clippy --workspace -- -D warnings`, changed-file Rust formatting, `git diff --check`, and Rust source line-cap check passed. The affected child messages endpoint returned HTTP 200 with persisted history during investigation.

## 2026-11-01 — Close child inspector and sync workspace on session switch

- Switching parent sessions now closes an open subagent inspector. Deleting the final active session also clears it. Regression tests cover both cases.
- The TUI status path and Git branch now follow the selected session's project. This also applies when starting with `--session`; tool execution was already scoped by the server session's project.
- The TUI now paints its base theme background across the full frame, including untouched cells, so native Terminal profile charcoal no longer bleeds through the app canvas. Added render tests for background coverage, custom backgrounds, elevated card colors, and geometry.
- Verification: `cargo check --workspace`, `cargo test --workspace` (TUI 476 passed), `cargo clippy --workspace -- -D warnings`, changed-file Rust formatting, `git diff --check`, and Rust source line-cap check passed.

## 2026-11-01 — Extend the foldable right drawer to the Chat bottom

- The right telemetry/side drawer now extends from the transcript top to the bottom inner edge of the Chat frame, alongside the composer and status line. Its width and transcript/composer column geometry remain unchanged; the drawer does not cover the composer.
- Added layout regression coverage for framed Chat layouts with different wrapped-input heights, and updated drawer geometry expectations.
- Verification: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, changed-file Rust formatting, `git diff --check`, and Rust source line-cap check passed.

## 2026-11-01 — Align the drawer and composer with a quiet gutter

- The right drawer now ends at the same bottom edge as the composer. A one-column gutter separates the drawer from both transcript and composer while preserving their shared width and text alignment.
- Added geometry assertions for the gutter and matching bottom edges across standard and wrapped-input layouts.
- Verification: `cargo check --workspace`, `cargo test --workspace` (all passed; TUI 477 passed), `cargo clippy --workspace -- -D warnings`, changed-file Rust formatting, `git diff --check`, and Rust source line-cap check passed.

## 2026-11-01 — Redesign subagent transcript cards

- Replaced the prompt preview in main-chat subagent cards with a compact agent name, running/completed/failed status, elapsed duration, and effective child model. Running cards retain the faster animated border; completed durations freeze in place.
- Keep card model/timer metadata through parent transcript reconstruction and session navigation. Restore it from child session records after reconnect, preferring authoritative completed duration over a stale running timer while retaining a frozen in-memory result.
- Added backward-compatible optional model metadata to subagent spawn events and regression coverage for rendering, event serialization, child catalog restoration, session switching, and stale timer reconciliation.
- Verification: `cargo check --workspace`, `cargo test --workspace` (all passed; TUI 485/485), `cargo clippy --workspace -- -D warnings`, changed-file Rust formatting, `git diff --check`, source Rust line-cap check (all files at or below 1,000 lines), and independent UI/lifecycle review passed. Full workspace rustfmt check was not used because it reports unrelated pre-existing formatting differences.

## 2026-11-03 — Make manager prompt unopinionated (Phase 10 Unit 19)

- Cleaned up `crates/mahcode-agent/src/system_prompts.rs` by removing opinionated orchestration instructions from `MANAGER_SYSTEM_PROMPT_TEMPLATE`. Behavioral preferences like `AGENTS.md` rules remain defined by project or steering context without hardcoded built-in runtime constraints.
- Updated `crates/mahcode-agent/src/system_prompts_tests.rs` to keep tests aligned with the clean template.
- Verification: `cargo check --workspace`, `cargo test --workspace` (all 1,300+ tests passed), `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), source line-cap check (all files < 1,000 lines).

## 2026-11-03 — Comprehensive Cmd+Backspace session deletion (Phase 10 Unit 20)

- Unconditionally pushed `PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)` in `TerminalGuard::new()` without blocking or failing on `supports_keyboard_enhancement()`, enabling Kitty keyboard protocol disambiguation (Super modifier) across Ghostty, WezTerm, Kitty, Foot, and modern iTerm2.
- Updated `crates/mahcode-tui/src/app_sessions_sidebar.rs`:
  - When composer is empty (`app.input.buffer.is_empty()` and search not focused): `Cmd+Backspace` (`SUPER`), `Ctrl+Backspace`, `Alt+Backspace`, `Ctrl+U` (`0x15`), `Cmd+H` / `Ctrl+H`, or Backspace / Delete immediately triggers the session delete confirmation dialog on the active or selected session.
  - When session list is focused (`Ctrl+B` or `/sessions`): `Cmd+Backspace`, `Ctrl+Backspace`, `Alt+Backspace`, `Ctrl+U`, `Delete`, `Backspace`, `d`, or `x` triggers the session delete confirmation dialog.
- Added `/delete` (alias `["/delete-session"]`) slash command in `COMMAND_CATALOG` and wired execution in `app_modal::handle_slash_command`.
- Verification: `cargo check --workspace`, `cargo test --workspace` (all 1,300+ tests passed; TUI 525 passed), `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), line count check (all files < 1,000 lines).

## 2026-11-03 — Configurable automatic and manual compaction (Phase 10 Unit 22)

- Added optional `.mc/compact.md` frontmatter for a compaction model and token threshold, with an optional custom synthesis prompt. Missing/empty settings use the built-in prompt and an 80% threshold from active-model context metadata; custom configured models can provide `context_window_tokens`, and genuinely unknown windows skip automatic compaction without repeated error events.
- Wired bounded, cancellation-aware automatic compaction into the shared runner used by manager and subagents. Checkpoint persistence is transactional and activated only after success. Failed attempts are guarded, and a one-shot additive continuation handoff survives restart without replacing core/profile prompts or polluting transcript history.
- Updated manual `/compact` to use the same settings, trigger-aware synthesis, bounded history, configured model, and continuation path. Added the bundled `compact-authoring` skill. Kept watcher/onstop compatibility and left `frontend/` untouched.
- Verification: `cargo check --workspace`, `cargo test --workspace` (1,390 passed across 16 suites), `cargo clippy --workspace -- -D warnings`, Rust source line-cap check (all files at or below 1,000 lines), `git diff --check`, and independent code/architecture review passed. Whole-workspace rustfmt check reports pre-existing formatting drift, so it was not used as a release gate.

## 2026-11-04 — Add configurable project watchdog controls (Phase 10 Unit 26)

- Added backward-compatible `enabled` configuration and `/watchdog on|off`; enabling creates `.mc/watchdog.md` with starter instructions and commented periodic frequency, while toggling preserves existing policy text and settings.
- Added the embedded `watchdog-authoring` skill and a concise system-prompt reference to all bundled internal authoring skills.
- Made watchdog updates project-wide and responsive during active root turns, including direct config edits. Added generation fencing and cancellation for watchdog follow-ups and compact operations; stop handoffs now preserve `/wait` processing across overlapping turn cleanup and manual disable/interruption.
- Verification: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, Rust source line-cap check (all files at or below 1,000 lines), `git diff --check`, and independent code review passed.

## 2026-11-05 — Show edit and write tool cards inline

- Edit/patch cards now render their complete custom file diff immediately, with split panes at wider widths and a unified layout for narrow cards. Write cards show the target path and numbered new contents in the same file-shaped panel. Both views preserve source whitespace and wrap by terminal-cell width; split diff tabs retain source-column alignment, including at narrow widths.
- Added buffer/rendering regressions for immediate display, long-line wrapping, indentation, tabs, CJK/combining glyphs, and very narrow card widths. Kept helper and test modules separate so every changed Rust file remains below 1,000 lines.
- Verification: `cargo check --workspace`, `cargo test --workspace` (all passed; TUI 533 passed), `cargo clippy --workspace -- -D warnings`, targeted Rust formatting checks, `git diff --check`, repository Rust line-cap check, and independent UI geometry review passed.

## 2026-11-05 — Install each iteration into the local `mc` command

- Updated `AGENTS.md` so every completed work unit installs and verifies the local CLI after its commit is pushed. The required `./scripts/daemon.sh build` refreshes release/debug builds and the installed `mahcode` executable used by the `mc` symlink; the instruction distinguishes this local install from publishing a crate and notes that running processes need a restart to load changes.
- Verification: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, and `git diff --check` passed. The required local install follows the commit push per the updated workflow.

## 2026-11-05 — Stop manual compaction and preserve narrow table structure

- Traced the “Local TypeScript Code Review” session in the local `mc` database. Manual `/compact` persisted its checkpoint and then incorrectly dispatched a follow-up generation; watchdog compaction uses a separate automatic path and should continue. Manual compaction now stops after persisting the checkpoint, while automatic watchdog compaction retains its continuation marker and follow-up generation.
- The checkpoint's four-column Markdown table was valid. The TUI flattened it into plain `Header: value` lines when its columns exceeded terminal width. Narrow fallback tables now render as bordered vertical row cards with display-width wrapping and aligned rails; normal wide tables retain their existing layout. Added regressions using the recorded checkpoint table and for manual versus watchdog compaction.
- Verification: `cargo check --workspace`, `cargo test --workspace` (all passed), `cargo clippy --workspace -- -D warnings`, changed-file Rust formatting, `git diff --check`, and the repository Rust source line-cap check passed. Independent review confirmed the manual/automatic behavior and table rendering, including the final border alignment fix. Workspace-wide rustfmt reports pre-existing formatting drift outside these changes.

## 2026-11-06 — Add gateway provider `autoDiscover` configuration, remove legacy CLI providers, and update README (Phase 10 Unit 31)

- Added `[providers.<name>]` configuration support (`base_url` / `baseUrl`, `api_key` / `apiKey`, `autoDiscover` / `autodiscover` / `auto_discover`, defaulting to `true`) in `mahcode-cli` (`config.rs` + `config_tests.rs`) and `mahcode-server` (`model_cache.rs` + `model_cache_tests.rs`).
- Added `discover_gateway_provider_models` in `mahcode-provider` (`model_catalog.rs`): queries WireLLM's `/api/providers` when `<name>` matches a specific WireLLM provider (such as `opencode-free`) and falls back to OpenAI `GET {base_url}/models` for generic gateways, registering discovered models under `<name>/<model-id>` with context window metadata.
- Removed the legacy CLI subprocess providers (`antigravity.rs`, `opencode_free.rs`, `cli_stream_provider.rs` and their tests) that spawned external `agy` / `opencode` binaries with flattened context, and filtered out legacy `cli://` / `opencode/` / `antigravity/` entries from `model_catalog_cache.json`.
- Wired gateway provider autodiscovery into startup discovery (`model_cache::run_discovery`), hourly refresh, and `POST /api/models/refresh` (`routes::refresh_models`), and documented configuration and `autoDiscover` in `README.md`.
- Verification: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, and line-cap check (< 1,000 lines per `.rs` file) passed.

## 2026-11-07 — First-Class MCP Server & Session Discovery Enhancements (Phase 10 Unit 34)

- Enhanced `search_sessions` MCP tool with dedicated subagent filtering options: `parent_only: bool` (to list only root chats), `subagents_only: bool` (to list only spawned subagents), and `parent_session_id: string` (to list subagents belonging to a specific parent).
- Optimized `get_session_logs` to omit verbose `thinking` blocks by default, drastically reducing token usage during session browsing, while allowing full inspection via `include_thinking: true`.
- Added fuzzy text search (`query: "..."`), message role filtering (`role: "..."`), and chronological index annotations (`index`) to `get_session_logs`.
- Added surrounding context navigation via `around_index` and `context_window` parameters, enabling agents to jump directly to search match anchors and retrieve surrounding history.
- Built and installed local binary via `./scripts/daemon.sh build` and restarted daemon on port 4040.
- Verification: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, line-cap check (< 1,000 lines per `.rs` file) passed.

## 2026-11-10 — Persist MCP Project Trust Registry in `MAHCODE_DATA_DIR` (Phase 10 Unit 40)

- Extracted `trust_registry_path_from_env(data_dir, xdg_config_home, home)` in `crates/mahcode-server/src/mcp_client/config.rs` so `trust_registry_path()` resolves to `<MAHCODE_DATA_DIR>/trusted-mcp-projects.json` when `MAHCODE_DATA_DIR` is set and non-empty, falling back to `XDG_CONFIG_HOME` and `HOME/.config`.
- Prevents containerized deployments (`MAHCODE_DATA_DIR=/data` on PVC, `HOME=/home/mahcode` on ephemeral rootfs) from losing `mahcode mcp trust` approvals across pod restarts and rollouts.
- Added unit test `trust_registry_path_prefers_mahcode_data_dir_then_xdg_then_home` in `crates/mahcode-server/src/mcp_client/config_trust_tests.rs`.
- Verification: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, line-cap check (< 1,000 lines per `.rs` file) passed.

## 2026-11-11 — Prefill watchdog command and preserve question choices in preview

- Marked `/watchdog` as a command that prefills its invocation on suggestion Enter, so users can add `on` or `off`; immediate commands such as `/model` and `/sessions` still execute.
- Updated question selection so focused choices appear in Tab preview, including when a recommended choice was initially selected. Explicit Enter toggles and multi-select choices remain respected. Added regressions for recommendation, deselection, free-text, and preview behavior.
- Added distinct question modes for confirmation and immediate text-entry prompts so their actions and footer hints match their behavior.
- Verification: `cargo check --workspace` and `cargo clippy --workspace -- -D warnings` passed; `cargo test -p mahcode-tui` passed (581 tests). `cargo test --workspace` is blocked by the unchanged provider test `openai_tests::test_find_image_files_with_spaces`, which expects a missing local image file. Repository-wide and changed-file rustfmt checks report pre-existing formatting drift; changed files were not wholesale reformatted. `git diff --check` passed; all Rust files are at or below 1,000 lines.

## 2026-11-11 — Show project compaction settings in the telemetry drawer

- Added a session-scoped compaction settings snapshot from the server, loaded with the canonical `.mc/compact.md` parser, and render it in the right telemetry drawer regardless of watchdog state. Snapshots refresh on turns, model changes, and compaction; they use the session model context window rather than the compaction synthesis override.
- Show configured and effective limits, the session/synthesis model, and whether instructions are custom or built in. Invalid config and unknown model context are reported accurately; custom prompt contents are not displayed.
- The drawer supports independent mouse-wheel and PageUp/PageDown scrolling, keeps a fixed scroll hint visible, and resets its offset on session changes. Tests cover overflow, keyboard routing, Unicode model IDs, short widths, and session lifecycle.
- Before the first server snapshot arrives, the drawer shows built-in compaction instructions and the default 80% threshold from local model metadata when available; a daemon snapshot then replaces the fallback with the session-resolved custom/default or unavailable state.
- Verification: `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, `cargo test -p mahcode-tui` (597 passed), `cargo test -p mahcode-server` (248 passed), `git diff --check`, and the Rust line-cap scan passed. `cargo test --workspace` is blocked by the unchanged provider test `openai_tests::test_find_image_files_with_spaces`, which expects a missing local image file. Workspace rustfmt check reports existing formatting drift.



## 2026-11-11 — Clarify MCP wait tools so clients stop polling

- Rewrote the inbound MCP tool descriptions for `wait_for_session`, `wait_idle`, `get_session_status`, and `send_message` (`wait` flag). They now state that `wait_for_session` blocks server-side until the agent is idle or asks a question, that clients should make one long call (up to 600s) and re-call on `timed_out`, and that `get_session_status` is a one-shot snapshot that must not be polled. Prompted by a Gemini client polling status every 2 seconds.
- Updated `docs/mcp-interoperability.md` to match.
- Verified a fresh install (empty HOME) auto-detects a local WireLLM at `127.0.0.1:8765`, writes config, discovers models, and completes a turn; verified `register_model` over MCP configures a non-default gateway with live model discovery.
- Verification: `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, `cargo test --workspace` (all suites passed), and the Rust line-cap scan passed.

## 2026-11-11 — Report TUI sessions to herdr for sidebar status and restart resume

- Added `crates/mahcode-cli/src/herdr.rs`: when the TUI runs inside a herdr pane (`HERDR_ENV=1`, `HERDR_SOCKET_PATH`, `HERDR_PANE_ID`), it claims the pane as agent `mahcode` (source `custom:mahcode`) over herdr's Unix socket API and mirrors the active session as `idle`/`working`/`blocked` (blocked while a question or permission modal is open), plus the session title via `pane.report_metadata`.
- On every session change it sends `pane.report_agent_session` with `resume_argv = ["mahcode","tui",("--address",<addr>),"--session",<id>]`, so herdr reopens the same session after a server restart. The bearer token is never put in the resume command (herdr persists it). Deliberate quit (`Ctrl+C`) sends `pane.release_agent`.
- Reports are diff-based (sent only on change, from the TUI tick), use strictly increasing `seq`, 250 ms socket timeouts, and are best-effort: a missing or stalled herdr never affects the TUI. Wired with three lines in `handlers.rs`.
- herdr 0.9.1 (installed locally) shows the agent in its sidebar and `herdr agent list` but ignores `resume_argv`; custom-agent resume needs herdr >= 0.9.5.
- Live check in a scratch herdr tab: `herdr agent list` showed `mahcode idle` with the session title; after `Ctrl+C` the pane was released.
- Tests in `crates/mahcode-cli/src/herdr_tests.rs` (fake herdr socket): state mapping, claim order and payloads, resume argv with remote address, diff-only sends, release-after-claim, missing socket.
- Verification: `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, line-cap scan passed; `cargo test --workspace --no-fail-fast` 1480 passed, 1 failed — the unchanged provider test `openai_tests::test_find_image_files_with_spaces`, which expects a missing local image file.

## 2026-11-12 — Print a resume command when the TUI exits

- Added `crates/mahcode-cli/src/resume.rs` with `resume_command(program, address, session)`, shared by the exit hint and the herdr `resume_argv` registration (herdr keeps the canonical `mahcode` name; the bearer token is never included).
- After a clean TUI exit the terminal is restored and `Resume this session with: <prog> tui [--address <addr>] --session <id>` is printed, where `<prog>` is the name the binary was invoked as (e.g. the `mac` shortcut).
- Live check in a scratch herdr tab: `Ctrl+C` printed `Resume this session with: mahcode tui --session <id>`.
- Tests in `crates/mahcode-cli/src/resume_tests.rs`. Verification: `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, `cargo test -p mahcode-cli --lib` (141 passed), line-cap scan passed.

## 2026-11-12 — Cross-origin access for standalone web/Android clients (Phase 11 Unit 1)

- New `crates/mahcode-server/src/cors.rs`: `MAHCODE_ALLOWED_ORIGINS` exact-origin allowlist (any scheme, e.g. `capacitor://localhost`; `*` honored only when `MAHCODE_API_TOKEN` is set; `null` never allowed). Allowlisted origins get credential-free 204 preflights and `Access-Control-Allow-Origin` + `Vary: Origin` on all `/api/*` responses. Non-allowlisted origins keep the existing 403 behavior.
- When a token is configured, allowlisted cross-origin requests must authenticate on every `/api/*` route; without a token (loopback dev) they behave like same-origin.
- `/api/ws` accepts the bearer via `Sec-WebSocket-Protocol: mahcode.v1, mahcode.bearer.<token>` (server echoes `mahcode.v1`) or `?access_token=` fallback; constant-time compare.
- `DaemonConfig.allowed_origins` wired from the CLI env. Documented in `docs/session-api.md` ("Cross-origin clients").
- Verification: `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, `cargo test -p mahcode-server` (259 passed, 10 new in `cors_tests.rs`), line-cap scan passed.

## 2026-11-12 — Standalone web client scaffold, Capacitor-ready (Phase 11 Unit 2)

- New `frontend/` SPA: Vite 6 + React 18 + TypeScript + Tailwind 3, `base: './'`, hash routing, Capacitor 7 config (`dev.mahcode.app`, `androidScheme: https`). Android native project not generated yet (no JDK/Android SDK on this machine); steps in `frontend/README.md`.
- Servers screen: persisted list of servers (name, base URL, optional token), `/api/health` check, server switch from sidebar. HTTP bearer header; WS bearer via `mahcode.v1` + `mahcode.bearer.<token>` subprotocols; reconnect with backoff, ping, resubscribe.
- Workspace: responsive sidebar/drawer of root sessions (search, project filter, live status), new-session dialog. Session view: subscribe→hydrate→replay, streaming markdown with highlighting, thinking blocks, tool cards, subagent links, retry/compaction/watchdog notices, question and permission prompts, steer-while-running with queue, stop, model picker (`PATCH selected_model`).
- Not yet: subagent session inspector, slash commands, compact/watchdog/rename/delete actions, attachments, bundle code-splitting. API gaps noted: `/api/agents` empty, no per-parent child history endpoint, no usage summary endpoint.
- Verification: `npm run build` clean, `npx vitest run` 22 passed, all files < 400 lines; smoke-tested read-only against the local daemon via the Vite proxy.

## 2026-11-12 — Web client overlay stacking fix (Phase 11 Unit 3)

- Root cause: the session header's `bg-bg/90 backdrop-blur` formed an un-indexed stacking context, so the model picker's `z-50` was trapped beneath the later, `relative` transcript; messages painted over the popover.
- New portal-based `Popover` (`frontend/src/components/ui/Popover.tsx`) with viewport-clamped/flip placement (`src/lib/anchor.ts`), Escape/outside-click close, arrow-key navigation, bottom sheet under 640px. `Sheet` also portals. Named z-index scale in Tailwind (`header`, `drawer`, `popover`, `modal`); header now opaque.
- Verification: `npm run build` clean, `npx vitest run` 26 passed (4 new placement tests); browser-checked header and composer pickers on a long transcript.

## 2026-11-12 — Daemon serves the embedded web UI (Phase 11 Unit 4)

- `mahcode-server` embeds `frontend/dist` via `rust-embed` (always on, `allow_missing`), served from the router fallback: SPA fallback to `index.html` for extensionless paths, 404 for unknown `/api/*` and missing files with extensions, 405 for non-GET/HEAD, traversal rejection, per-extension Content-Type, `immutable` caching for `assets/*` and `no-cache` otherwise. Without a bundle a status page explains how to build it. Static files never require the API token.
- `build.rs` tracks `frontend/dist` (creating it empty when absent to avoid perpetual rebuilds). `scripts/daemon.sh build` builds the frontend first (warns and continues without npm). Dockerfile gains a `node:22-alpine` frontend stage. Startup log reports whether the web UI is embedded.
- Verification: `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, `cargo test -p mahcode-server` (268 passed, 12 asset tests), line-cap scan passed; throwaway release daemon on port 4141 served `/`, hashed assets, and SPA routes correctly.

## 2026-11-12 — Session pin/archive metadata and live delete (Phase 11 Unit 5)

- `SessionRecord` gains `pinned_at` / `archived_at` (idempotent migration). `PATCH /api/sessions/{id}` accepts `pinned` / `archived` booleans (set keeps existing timestamp, false clears; `updated_at` untouched). New events `session_metadata_changed` and `session_deleted`, broadcast to all WS clients.
- `DELETE /api/sessions/{id}` now latches manual stop, cancels the run tree, waits up to 10s, then deletes (children cascade, `session_deleted` per session, children first). Previously it returned 409 for running sessions. Stale running rows without a runner are deleted.
- TUI `/sessions` catalog hides archived sessions and reloads on metadata/delete events.
- Verification: `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, `cargo test --workspace` all green (server 274 tests); line-cap scan passed.

## 2026-11-12 — Web client: project sidebar, slash commands, telemetry panel, diff cards (Phase 11 Units 6–8)

- Sidebar (Unit 6): Codex/Antigravity-style tree — Pinned group, collapsible per-project groups ordered by activity (6 recent + "See all (N)"), compact times, running/faulted/unread indicators, hover actions (archive, pin, ⋮ menu: rename inline, pin, mark unread, copy ID / resume command, archive, delete with confirm), sort/show-archived menu, live updates from `session_*` events, optimistic updates with rollback toasts.
- Slash commands (Unit 7): TUI-identical catalog (`/new`, `/model(s)`, `/compact`, `/watchdog on|off`, `/rename`, `/sessions`, `/delete`, `/clear`, `/refresh-models`, `/refresh-providers`, `/help`, `/exit`) with popover, prefix/alias filtering, immediate vs prefill behavior. Telemetry chip (context ring with compaction tick, watchdog eye) opens a popover/sheet or pinned right panel with context, tokens, compaction, watchdog toggle, session details; math mirrors `telemetry.rs`.
- Diff cards (Unit 8): edit/multiedit/write/patch tool cards render git-style unified diffs (Myers, 3-line context hunks, word-level highlights, highlight.js by extension, TUI diff colors, show-more cap, Raw toggle, error-first layout); shell/read/grep summaries.
- Verification: `npm run build` clean, `npx vitest run` 104 passed (13 files); each feature browser-checked against the local daemon using throwaway sessions only.

## 2026-11-12 — Slash menu stale-highlight fix (Phase 11 Unit 9)

- Slash popover rows set the highlight on `pointerenter`, so a menu opening under a resting cursor could preselect `/delete` and a fast Enter would run it. Highlight now moves only on real pointer movement and is keyed to the query (`resolveSelection` in `frontend/src/lib/commands.ts`); new queries reset to the top match.
- Verification: `npm run build` clean, `npx vitest run` 107 passed (new regression tests: stale highlight reset, clamping, every command's full name + Enter runs that command).

## 2026-11-12 — Android app (Capacitor) builds and installs over USB (Phase 11 Unit 10)

- Generated `frontend/android` (Capacitor 7, compileSdk/targetSdk 35, appId `dev.mahcode.app`). Network security config allows cleartext only to `localhost`/`127.0.0.1` so `adb reverse tcp:4040 tcp:4040` reaches the Mac daemon; remote daemons must use HTTPS.
- Debug APK built with Gradle (JDK 21, Homebrew Android command-line tools) and installed on a Galaxy S24 Ultra; daemon restarted with `MAHCODE_ALLOWED_ORIGINS=https://localhost` (preflight 204). USB workflow documented in `frontend/README.md`.

## 2026-11-12 — Helm: allow the Android app origin (Phase 11 Unit 11)

- `helm/mahcode` gains `allowedOrigins` (default `https://localhost`, the Capacitor Android origin) rendered as `MAHCODE_ALLOWED_ORIGINS`. Cloud daemon redeployed with the Phase 11 server (CORS, WS subprotocol auth, embedded web UI).

## 2026-11-12 — Client token storage and XSS hardening (Phase 11 Unit 12)

- Tokens split from server metadata: Android stores them in Keystore-backed AES-GCM storage (`@aparajita/capacitor-secure-storage@7.1.6`); web keeps them in localStorage only when "Remember token" is on (default off on web), else sessionStorage. Plaintext tokens migrated on first launch without data loss on failure.
- Tokens are only saved/sent for HTTPS or loopback URLs (form, HTTP client and WS client all enforce). WS token only via `mahcode.bearer.` subprotocol.
- Android: backups and device transfer disabled (`allowBackup=false`, data extraction rules), `allowMixedContent: false`, WebView debugging only in debuggable builds.
- Markdown: `skipHtml`, links/images restricted to http/https/mailto/relative.
- Verification: `npm run build` clean, `npx vitest run` 127 passed, `npx cap sync android` + `./gradlew assembleDebug` succeeded.

## 2026-11-12 — Server security hardening (Phase 11 Unit 13)

- `mahcode-core::env_scrub`: secrets (`MAHCODE_API_TOKEN`, `WIRELLM_API_KEY`, `MAHCODE_ORACLE`, `*_API_KEY`, `*_API_TOKEN`, `*_ACCESS_TOKEN`, `*_SECRET*`, `*_PASSWORD*`, provider key names) removed from agent-influenced child processes: shell tool, OCR helpers, stdio MCP servers (configured `env` still applied), DonSeTch. Opt-in passthrough via `MAHCODE_TOOL_ENV_PASSTHROUGH`.
- `/api/ws` no longer accepts `?access_token=`; header or `mahcode.bearer.` subprotocol only.
- Failed-auth throttling per client IP (10 failures/60s → 429 + `Retry-After` for 5 min; IPv6 /64; bounded memory). Client IP from `ConnectInfo` with right-most-untrusted `X-Forwarded-For` behind `MAHCODE_TRUSTED_PROXIES` (default loopback + private ranges).
- Security headers on all responses (nosniff, no-referrer, DENY framing); full CSP on HTML; HSTS when forwarded proto is https from a trusted proxy. WS message/frame cap 8 MiB. Startup warning for tokens < 32 chars.
- `docs/security.md`: threat model, checklist, known limits (single shared token; `/proc/<pid>/environ` still readable by same-user tools on Linux).
- Verification: `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, `cargo test --workspace` (1536 passed), line-cap scan passed; CSP checked against the built bundle.

## 2026-11-12 — Phase 12 planned: remote access & relay

- Plan documented in `docs/plans/phase12-remote-access.md`: 12.1 clients stop retrying on 401/429, 12.2 secrets as files + non-dumpable daemon, then the E2E-encrypted relay with QR/link pairing, MCP tools gated by human confirmation, and future macOS client.

## 2026-11-12 — Clients stop retrying on rejected tokens (Phase 12 Unit 12.1)

- `frontend/src/store/authState.ts`: per-server in-memory auth state (`ok` / `token_rejected` / `throttled until`), `Retry-After` parser (seconds or HTTP-date, default 300 s).
- HTTP client: 401 → token rejected, 429 → throttled; while either holds, requests fail locally without hitting the server.
- WS client: after a failed connect, one `/api/health` probe (≤ 1 per 15 s); 401 stops reconnecting, 429 pauses until `Retry-After`; network errors keep backoff. `connect`/`reconnectNow` respect the state.
- UI: `AuthNotice` banner ("Token rejected — update the token" / "Too many failed attempts — retry in N min"), sidebar footer status, server list row states; saving the server form clears rejection and rebuilds the socket.
- Verification: `npm run build` clean, `npx vitest run` 147 passed.

## 2026-11-12 — Secrets as files, root drop, non-dumpable daemon (Phase 12 Unit 12.2)

- `mahcode-core::secrets`: `<NAME>_FILE` for every scrubber-sensitive name (`MAHCODE_API_TOKEN`, `WIRELLM_API_KEY`, `OPENAI_API_KEY`, `*_API_KEY`, `*_API_TOKEN`); file beats env, trailing whitespace trimmed, empty/missing file aborts startup with name+path only. Resolved once into a write-once store; never written back to the environment. Secret lookups in server/MCP config go through `secrets::get`.
- `mahcode-cli::privilege`: `serve` reads secrets, then (Linux, `MAHCODE_RUN_AS`/`--run-as uid:gid`, root only) `setgroups([])` → `setgid` → `setuid`, verifies root cannot be regained, then `prctl(PR_SET_DUMPABLE, 0)` (always on Linux), all before the tokio runtime starts.
- Helm: `secretsAsFiles: true` (default) mounts `mahcode-secrets` at `/run/secrets/mahcode` 0400 root-owned, `*_FILE` env + `MAHCODE_RUN_AS=1000:1000`, container starts as root with caps dropped except SETUID/SETGID, no privilege escalation; probes read the token file and pass the header via stdin. Rollback: `--set secretsAsFiles=false`.
- `docs/security.md` updated (new model, remaining limits: tools share uid 1000 with data dir; separate tool uid is future work).
- Verification: `cargo check`, `cargo clippy -D warnings` clean, `cargo test --workspace` 1553 passed, line cap OK (max 999); Linux privilege code clippy-checked for aarch64-unknown-linux-musl; `helm template`/`helm lint` both modes. Real drop not yet exercised on Linux (first cloud rollout).

## 2026-11-12 — Cloud rollout of Unit 12.2

- Deployed to oracle/mahcode. Helm upgrade hit a server-side-apply conflict on `mahcode-config` (a hand-applied ConfigMap carried the WireLLM key in plaintext plus an extra model). Chart now renders model names from `wirellm.models` values and never contains provider keys (key comes from the mounted secret file); upgraded with `--force-conflicts`.
- Verified in pod: PID 1 Uid/Gid 1000, no supplementary groups; as uid 1000 `/proc/1/environ` and `/run/secrets/mahcode/api-token` are denied and no secret env vars are present; `/api/health` 200 with token; model discovery works.

## 2026-11-12 — Relay design doc (Phase 12 Unit 12.3)

- `docs/plans/phase12-relay-design.md`: relay-server subcommand, tunnel framing, Noise IK (prologue, chunking, cross-language vectors), inner JSON protocol, pairing with typed 6-digit code derived from handshake hash + fingerprint, internal loopback relay token with relay-caller restrictions, client-token hash sync, close codes, schemas, threat model, units 12.4–12.7.

## 2026-11-12 — Frontend relay client and pairing (Phase 12 Unit 12.5)

- `frontend/src/relay/`: Noise IK (noble curves 1.9.7 / ciphers 1.3.0 / hashes 1.8.0), chunked framing, secure socket, multiplexed `RelayChannel`, virtual WebSocket, pairing (link parse, gate hash, SAS code + fingerprint). Cross-language vectors from `crates/mahcode-server/tests/fixtures/noise_ik_vectors.json` pass.
- `api/transport.ts` + `relayTransport.ts`: ApiClient/WS run over the relay for `kind: "relay"` servers; close codes map to auth state (4401/4403 revoked, 4429 throttled).
- UI: Pair screen (QR scan via `@capacitor-mlkit/barcode-scanning` 7.5.0, paste link, `mahcode://pair` deep link via `@capacitor/app` 7.1.2 — always requires tapping Pair), auto-add "<name> (via relay)", Paired devices list/revoke. Relay secrets in secure storage (`mahcode.relay.v1.<id>`).
- Verification: `npm run build` clean, `npx vitest run` 189 passed, `cap sync` + `assembleDebug` OK.

## 2026-11-12 — Relay server, daemon relay client, CLI, Helm (Phase 12 Unit 12.4)

- `mahcode-server`: `relay_proto/` (ids, tunnel frames, control msgs, snow Noise IK, inner protocol, pairing), `relay/` (`mahcode relay-server`: sqlite, enroll token file, /v1/tunnel /v1/connect /v1/pair, hub, limits), `relay_client/` (outbound tunnel + reconnect, Noise responder, loopback HTTP/WS proxy with internal token, pairing, device admission + token-hash sync), `routes_relay.rs`, `mcp_relay_tools.rs` (status/list/revoke only), `db_relay_devices.rs`; relay callers get 403 on sensitive routes.
- CLI: `mc relay connect|status|pair|devices|revoke|disconnect`; `pair` TTY-only, refuses under `MAHCODE_TOOL_PROCESS` (set on shell/MCP subprocesses), terminal QR, typed 6-digit SAS code.
- `helm/mahcode-relay`: root start → drop to 1000:1000, read-only rootfs, enroll token 0400 file, IngressRoute + cert for relay.example.com.
- Tests: Noise vectors fixture (shared with frontend), `relay_e2e.rs` pairing + HTTP + WS + revocation through the relay.
- Verification: `cargo check`, `cargo clippy -D warnings` clean, `cargo test --workspace` 1590 passed, line cap OK, `helm lint`/`template` OK, frontend vectors 189 passed.

## 2026-11-12 — Relay deployed (Phase 12 Unit 12.8 partial)

- Image with `relay-server` pushed; `helm/mahcode-relay` installed in oracle/mahcode; cert `mahcode-relay-cert` ready; `https://relay.example.com/healthz` → ok. Enroll token in secret `mahcode-relay-secrets` (local copy `~/.config/mahcode/relay-enroll-token`, 0600).
- Local Mac daemon registered as "Home MacBook", tunnel state online. New APK installed on phone. Pairing (`mc relay pair`) pending — human-only by design. Security review (12.8) still to do.

## 2026-11-12 — macOS thin client (Phase 12)
- New `macos/`: Swift + AppKit + WKWebView app (`mahcode.app`, arm64, macOS 13+), built with Command Line Tools `swiftc` only through `scripts/macos-app.sh` (`--skip-web`, `--install`, `--dmg`, `--test`). It bundles `frontend/dist` in `Contents/Resources/web` and serves it on `mahcode-app://app/` from a `WKURLSchemeHandler` (MIME types, SPA fallback, traversal guard). The `mahcodeMac` reply bridge offers Keychain storage (service `dev.mahcode.app`, `mahcode.*` keys only), opening http(s) URLs externally, and draining buffered `mahcode://pair` deep links. The app is ad-hoc signed with the hardened runtime, and its icon comes from the favicon mark (`macos/AppIcon.svg`). Size: app 1.2 MB (executable 156 KB), DMG 464 KB.
- Frontend: `src/lib/platform.ts` (`android` | `macos` | `web`). The vault uses a Keychain backend on macOS, remember-token defaults on for macOS, and the macOS deep-link listener uses the `mahcode:deeplink` event plus a drain. On macOS the pair screen sends `platform: 'macos'` with device name "Mac". The QR scanner and Capacitor App deep links stay Android-only.
- Daemon: custom-scheme origins already matched exactly, so no logic change was needed. New cors tests cover `mahcode-app://app` for the allowlist, preflight, REST and WS upgrade. The relay already accepted `macos` and does not check `Origin`. Helm `allowedOrigins` now defaults to `https://localhost,mahcode-app://app` (not deployed).
- Gates: `cargo check`, `cargo clippy -D warnings` clean; `cargo test --workspace` 1594 passed; no `.rs` file over 1,000 lines; frontend vitest 201 passed (was 189) and typecheck clean; Swift harness 44 passed.
- Verified live against the local daemon restarted with `MAHCODE_ALLOWED_ORIGINS=https://localhost,mahcode-app://app`. Preflight returned 204 with ACAO and the WS upgrade 101; an unlisted origin got 403. In the WKWebView: `isSecureContext` true, fetch 200, WebSocket open, Keychain round trip OK, and the UI rendered (snapshot). `mahcode://pair?...` reached the app on cold launch (buffered) and while running (pushed), and a malformed link showed an inline error without a crash.
- Follow-ups from the same session:
  - `--install` now installs to `/Applications`, keeps a single copy, and makes the app findable by Raycast and Spotlight. `--dmg` builds a drag-to-Applications DMG.
  - New daemon switch `MAHCODE_WEB_UI=0`, Helm `webUI: false` by default: the daemon serves only the API, and every non-API path returns a plain 404. This is now the Helm default. Verified on a temporary daemon.
  - Server-switch fix: the app remembers the last session per server (`store/lastSession.ts`) and clears the URL hash on disconnect. A session id that doesn't exist on the current server now falls back to the empty state instead of "session not found".
  - Gates: `cargo test --workspace` 1596 passed, clippy clean, vitest 205 passed, typecheck clean.

## 2026-11-12 — Cloud redeploy: API-only + macOS origin

- Image pushed, helm rev 17 (`webUI: false`, allowedOrigins `https://localhost,mahcode-app://app`). Verified: `/`, `/index.html`, `/assets/*` → 404 text/plain; `/api/health` 401 without token, 200 with; preflight + GET from `mahcode-app://app` → 204/200 with matching ACAO.

## 2026-11-12 — Personal settings moved to git-ignored `local.env`

- New `local.env.example` (template, no secret values: paths only) and git-ignored `/local.env`; shared loader `scripts/local-env.sh` (environment > `local.env` > defaults; bash 3.2 safe; `MAHCODE_LOCAL_ENV` overrides the path). `scripts/daemon.sh` loads it and prints the loaded file on start/restart.
- New `scripts/cloud-deploy.sh [daemon|relay|all] [--no-build] [--dry-run]`: buildx arm64 push to `$IMAGE_REPO:$IMAGE_TAG`, `helm upgrade --install` with `--set-string` image/ingress.host/namespace/imagePullSecrets, rollout restart + status; fails with a list of missing settings. `scripts/publish_and_deploy.sh` now just execs it and no longer commits/pushes git.
- Helm defaults genericized: `ghcr.io/example/mahcode`, `mahcode.example.com`, `relay.example.com`, `imagePullSecrets: []`. Docs (`relay.md`, `security.md`, README, `macos/README.md`) and `pairing.test.ts` use example hosts; new `docs/guides/local-config.md` (incl. macOS "start the daemon from your own terminal" note).
- Verification (no deploy, daemon untouched): `--dry-run` renders of both charts are byte-identical to the pre-change renders with the live values (`helm get values`: daemon sets only image repo/tag; relay none). `bash -n` on all scripts OK (shellcheck not installed); env-over-file precedence and missing-var errors tested. Frontend vitest 205 passed, typecheck clean. No Rust touched.

## 2026-11-13: Session TTL and background auto-delete (MCP)

- Storage: an idempotent migration adds a nullable `sessions.ttl_seconds` (NULL means the session never expires, which covers all existing sessions and every HTTP/UI/TUI session). `SessionRecord.ttl_seconds` is serialized read-only, so it appears in v1 session reports, `search_sessions` and `get_session_status`. `get_session_status` also returns `expires_at`.
- MCP: `create_session` accepts an optional `ttl_seconds`, and the new `set_session_ttl {session_id, ttl_seconds|null}` changes or clears it. The value must be an integer between 300 and 7,776,000; anything else is a tool error, and `create_session` validates before it inserts anything. A TTL can be set only on a top-level session; a subagent session is rejected because it is deleted with its parent. There is no setter in the HTTP API, Web UI or TUI.
- Activity: the newest timestamp across the whole tree, read by `Database::tree_last_activity`. It takes the max of `created_at`, `updated_at` and `status_changed_at`, plus the newest message and newest tool call of every descendant, normalizing seconds/millis/micros. Inserting a message does not bump `updated_at`, because the UI uses that column for list ordering. The sweeper therefore reads message and tool-call timestamps directly instead of changing what gets written.
- Deletion: the v1 `DELETE /api/v1/sessions/{id}` body moved into the shared helper `session_delete::delete_idle_session_tree`, which never cancels anything. The helper refuses a busy tree and returns 409. Busy means any of these: a turn lock is held, a row is `running`, a background reaction is pending, and, new in this unit, a registered cancellation token or an active child-control runner. Child sessions are removed by the FK cascade, together with transcript files, todo state and child-control handles. `SessionDeleted` is broadcast for each session, descendants first.
- Sweeper: `session_ttl::spawn_session_ttl_sweeper` starts in `daemon::start_server` and is aborted on shutdown. It first runs 120 s after startup, then every 30 min by default; `MAHCODE_SESSION_SWEEP_INTERVAL_SECS` overrides the interval, with a minimum of 60. It uses `MissedTickBehavior::Skip`. `sweep_expired_sessions(state, now)` is deterministic, skips busy trees, logs deleted ids at info, and logs and skips per-session errors.
- Files: new `session_ttl.rs`, `session_ttl_tests.rs`, `session_delete.rs` and `db_session_ttl.rs`. Edited `db.rs`, `db_migrations.rs`, `db_session_api.rs`, `mcp.rs`, `mcp_tools.rs`, `routes_session_api.rs`, `routes_session_meta.rs` (`child_is_active` is now pub(crate)), `daemon.rs` and `lib.rs`. Tests updated: `db_migration_tests.rs`, `mcp_tests.rs` (16 tools), `routes_tests.rs` and the cli `project_session_tests.rs`. Docs: `mcp-interoperability.md`, `session-api.md`, README.
- Gates: `cargo check --workspace` and `cargo clippy --workspace -- -D warnings` are clean. `cargo test --workspace` passed 1,605 tests (9 of them new TTL tests, plus the extended migration test). No `.rs` file is over 1,000 lines (largest 999). Not committed and the daemon was not restarted, as instructed.

## 2026-11-13: Image attachments in the web/mobile/macOS composer

- Wire format: the same one the TUI uses. An image reaches the model as the absolute path of an image file on the daemon host, written into the user message text. In the TUI, a dropped or pasted file path is shown as a badge (`widgets/input.rs`), and `mahcode-provider/src/openai.rs::find_image_files_in_text` inlines every existing image path of the latest user turn as a base64 `image_url` part. Only the OpenAI-compatible provider does this. Anthropic, Gemini and ChatGPT ignore images, as they already did for the TUI.
- Daemon (new `routes_attachments.rs` and `routes_attachments_tests.rs`): remote clients can't reference files on the daemon host, so they upload the bytes first.
  - `POST /api/sessions/{id}/attachments {data: base64, mime_type?}` checks that the session exists and sniffs PNG, JPEG, GIF or WebP from the magic bytes. Images up to 10 MiB are accepted, with a 13.4 MiB body limit on that route only. The file is stored at `<transcripts>/attachments/<session>/<uuid>.<ext>` and the route answers `201 {name, path, mime_type, size}`, where `path` is absolute.
  - `GET /api/sessions/{id}/attachments/{uuid.ext}` serves the bytes. Names are strictly validated, so traversal returns 400.
  - `TranscriptManager::attachments_dir`; `delete_sessions` also removes a session's attachments folder.
  - These are legacy `/api` routes, so they get the same auth layer as the others.
- Frontend:
  - `lib/attachments.ts` holds validation, the limit of 8 images, payload building, `buildMessageContent` (paths appended one per line) and `splitAttachments` (the transcript parser).
  - `lib/imageResize.ts` downscales images to at most 2048 px and re-encodes them as JPEG or WebP at quality 0.85, or keeps PNG when the image has alpha. It keeps each image at 2.75 MiB or less, so the base64 body fits the relay's 4 MiB request cap.
  - `lib/attachmentCache.ts` and `session/sendAttachments.ts` upload the images, then send the composed text over the existing WS `send_message`.
  - `components/session/useComposerAttachments.ts` and `Attachments.tsx` add a window-wide drop zone with a dashed accent highlight, image paste, a "+" file picker (`accept="image/*"`), a strip of 48 px thumbnails with a remove button (shown on hover, always visible on touch devices), inline errors, and a spinner on Send while uploading.
  - In the transcript, sent images appear as 64 px thumbnails fetched through ApiClient (works over the relay), and a click opens a lightbox.
  - `lib/dropGuard.ts` stops a dropped file from navigating the page or webview away.
  - `TransportResponse.arrayBuffer()` was added for both the direct and relay transports.
- macOS: `WebWindowController` implements `runOpenPanelWith` with an `NSOpenPanel` sheet, because file inputs did nothing without it.
- Gates:
  - `cargo check` and `cargo clippy --workspace -- -D warnings` are clean.
  - `cargo test --workspace` passed 1,617 tests, 8 of them new attachment tests, including a 6 MiB upload.
  - No `.rs` file is over 1,000 lines.
  - Frontend: vitest passed 225 tests (new: `attachments.test.ts`, `sendAttachments.test.ts`, `Transcript.test.tsx`, plus http and relayTransport cases), typecheck is clean, and the build succeeds.
  - `scripts/macos-app.sh --skip-web` compiles; it was not installed.
- Not verified live: real drag, drop and paste in a browser, WKWebView or the Android WebView, and a real model call with an uploaded image. The daemon was not restarted and nothing was committed.

## 2026-11-13: Antigravity-style sidebar and project removal (web UI)

- Sidebar look (`frontend/src/components/layout/Sidebar.tsx` and `sidebar/*`):
  - The purple "New session" button is gone. The top of the sidebar is now a data-driven primary nav (`sidebar/navItems.ts`, an array of `{id, icon, label, onClick, visible}`), rendered by `sidebar/PrimaryNav.tsx`. Its rows are "+ New conversation" and "Search".
  - Clicking Search turns that row into an inline search input; Esc or the X closes and clears it. The old big search box is removed.
  - An "Automations" entry is reserved for the future scheduler. It is hidden unless `features.automations` is on (`lib/features.ts`). That toggle is off by default and is set through `localStorage['mahcode.features'] = '{"automations":true}'`.
  - Rows use 13px text and are 30px tall on hover-capable devices and 40px on touch devices. Corners use `rounded-md`, with neutral grey hover and active backgrounds.
  - Session titles line up with the project names, the age is shown right-aligned in grey, and "See all (N)" is grey.
  - The bottom of the sidebar has a pinned "Settings" row with a gear icon, which opens the existing servers screen (`onSwitchServer`). A compact status line (dot · server · version · live) and a refresh button sit on the same row.
  - The mobile drawer is unchanged in behavior.
- Project removal:
  - Root cause: the daemon had no `DELETE /api/projects/{id}` route (`Database::delete_project` existed but nothing called it), and the UI had no action for it.
  - Semantics: `sessions.project_id` is `NOT NULL ... ON DELETE CASCADE`, so the daemon cannot unregister a project and keep its sessions. A bare row delete would also leave transcript files behind.
  - The new `routes_projects.rs` handles the route. It pre-checks every root tree in the project and answers 409 with nothing deleted if any session is busy (running, a pending reaction, a registered runner or an active child). Otherwise it deletes each tree through `session_delete::delete_idle_session_tree`, which removes transcripts and attachments, publishes `SessionDeleted`, and does not cancel anything. It then deletes the project row.
  - If a session appeared during the deletion, the route answers 409 and keeps the project. It answers 404 for an unknown project, and returns `{id, deleted_sessions}` on success. The project directory on disk is never touched.
  - UI: the project "…" menu has a new "Remove project…" item. It opens `RemoveProjectDialog`, which shows the number of sessions that will be deleted, notes that files are not touched, and warns when sessions are running.
  - `session/projectActions.ts` sends the request and updates the client state. On success it removes the deleted sessions locally, clears the open session if it was among them, and refreshes. A 409 shows "still running, stop it first", a 404 resyncs the list, and a 405 says to update the daemon. `ApiClient.deleteProject` was added.
- Gates:
  - `cargo check --workspace` and `cargo clippy --workspace -- -D warnings` are clean.
  - `cargo test --workspace` passed 1,617 tests with 0 failures, including 4 new tests in `routes_projects_tests.rs`.
  - No source file is over 1,000 lines.
  - Frontend: vitest passed 239 tests (new: `navItems.test.ts`, `projectActions.test.ts`, `http.projects.test.ts`). Typecheck is clean and the build succeeds.
  - Visual check: headless Chromium screenshots of the `vite preview` build with a mocked API, covering dark and light themes, the 412px drawer, search, and the remove dialog and its result.
- Not verified: removal against a live daemon, or over the relay.

## 2026-11-13: Quiet tool rows, subagent rows and read-only subagent overlay (web UI)

- Tool calls (`frontend/src/components/session/ToolCard.tsx`, `tools/QuietToolRow.tsx`, `tools/labels.ts`):
  - `toolKind()` in `tools/registry.ts` sorts each call into one of three kinds. Edit, write and patch calls that have diffable args keep their open diff cards. `subagent` and `spawn_agent` calls get a subagent row. Everything else becomes a quiet row, including read, glob, grep, ls, agents, skill, web_*, todo, question, shell and unknown tools.
  - A quiet row is a single 12px muted line with no card: a small status glyph (spinner, faint check, or red × with red text on error), a verb and a subject. Examples: "Read …/src/lib/x.ts · L10–14", "Searched **/agents/*", "Ran cargo test", "Looked up agents equity-researcher". The verb switches to the "-ing" form ("Reading") while the call runs.
  - Rows are collapsed by default. A click expands them inline with a left rule, showing arguments (the command for shell) and the existing output section. Consecutive rows stack tightly.
  - Verbs follow the TUI's compact `tool · action · subject` rows.
- Subagent rows (`tools/SubagentRow.tsx`, `tools/subagent.ts`):
  - A compact row showing the agent display name, a one-line task, the status (Working, Done, Failed or Status unknown) and the elapsed time.
  - Elapsed time is live from the `subagent_spawned` time and final at `subagent_completed`. For history it comes from the persisted `duration_ms`.
  - While the subagent works, the label has a shimmer sweep and the row has a faint accent sweep. Both are turned off under `prefers-reduced-motion` (`index.css`).
  - When the child session id is known, a click opens the overlay. Otherwise it toggles inline details.
- Read-only overlay (`SubagentOverlay.tsx`, `session/useChildSession.ts`, `session/childEventLog.ts`):
  - On phones the overlay is full-screen; from `md` up it is a right-side drawer. The header has back (nested), the agent name, status, elapsed time, a "View only" pill and close. Esc pops one level and the backdrop closes everything.
  - The transcript uses the same `Transcript` rendering. There is no composer, only a footer saying input goes to the parent.
  - Nested subagent rows inside the overlay open a stacked overlay (`openChildAt` / `popChild`).
  - Live data needs no new subscription: the daemon already routes every descendant's events to a socket subscribed to the parent (`ws.rs`, `child_sessions`). The overlay reuses the existing socket, so it works over the relay too.
  - A running child's transcript is persisted only when the child finishes. `SessionView` therefore keeps a capped per-child `ChildEventLog` of descendant events. The overlay hydrates from REST and replays the log while history is still only the task prompt, then follows live events. On `subagent_completed` it re-hydrates from the persisted transcript.
  - Child sessions are read-only everywhere. `SessionViewState.parentSessionId` is set from the hydrated record, `SessionView` hides the composer when the record or the state marks a child (and disables it until the session's role is known), and `useSession.send` refuses on child sessions.
- Server (`crates/mahcode-server/src/db_child_links.rs`, `routes_messages.rs`):
  - A foreground `subagent` result is the child's final text, so after a reload the web UI had no way to link the call to its child. `GET /api/sessions/{id}/messages` now adds `tool_calls[].child_session_id` to subagent calls.
  - Background calls keep the id from their JSON result. A foreground call is matched to the earliest unused direct child whose first user message (the trimmed spawn task, persisted before the child runs) equals the call's `prompt`/`task`.
  - This is read-side only, with no schema change. It was chosen over persisting the spawn `call_id` because that would mean changing the agent result-sink trait.
- Gates:
  - `cargo check` and `cargo clippy --workspace -- -D warnings` are clean.
  - `cargo test --workspace` passes, with 4 new tests in `db_child_links_tests.rs`.
  - No `.rs` file is over 1,000 lines.
  - Frontend: vitest passed 271 tests (new: `ToolRows.test.tsx`, `tools/labels.test.ts`, `tools/subagent.test.ts`, `session/childSession.test.ts`). Typecheck is clean and the build succeeds.
  - Visual check: headless Chromium screenshots of statically rendered rows and the overlay panel in dark mode.
- Not verified:
  - A live daemon with real foreground and background subagents, including opening one mid-run.
  - The relay path.
  - Light theme.
  - Real Esc and click interaction. There is no DOM test environment; it is covered by the pure stack and key helpers plus static renders.
- Known caveat: `cargo clippy --all-targets` reports existing lints in `assets_tests.rs` and `mahcode-tui` tests, which were not touched.

## 2026-11-13: Desktop server tabs in the sidebar (web UI)

- Switching servers on desktop moved from the Settings row at the bottom of the sidebar to a tab strip at the top of the sidebar, above "New conversation".
  - The strip shows wherever the persistent sidebar is shown (`lg` and up, including the macOS app window). The mobile drawer is unchanged.
  - Files: `components/layout/sidebar/ServerTabs.tsx` (view) and `sidebar/serverTabModel.ts` (pure model).
- Each tab is a compact pill with a status dot, a truncated name and a link glyph for relay servers. The active tab gets a raised background and an accent underline.
  - Dot colours: green = connected or reachable, amber = connecting or reconnecting, red = token rejected, throttled or unreachable, grey = unknown, relay, or no token on this device.
  - Pairing's " (via relay)" suffix is dropped from tab labels because the glyph shows it.
  - Overflow: the strip scrolls horizontally (the vertical wheel scrolls it too), with fade edges.
  - A trailing ⌄ menu lists every server with its status and shortcut, plus "Add server…", "Pair via relay…" and "Manage servers…" (the existing server list).
- Switching (`App.tsx` `switchServer`) happens immediately, with no health round trip first.
  - The daemon version is cached per server and refreshed in the background.
  - The workspace remounts and restores that server's last session (`store/lastSession.ts`).
  - `useWorkspaceData` keeps an in-memory, per-server cache of projects, sessions and models, so switching back paints at once while a refresh runs.
  - A server whose token is not remembered, or whose relay pairing is missing or revoked, opens the server list, which prompts for what is missing.
- Keyboard: Cmd+1..9 on Apple platforms and Ctrl+1..9 elsewhere switch to server N. Combinations with Alt or Shift are ignored. The tooltips read "Main — ⌘1 · connected".
- Background status (`session/probeScheduler.ts`, `session/useServerProbes.ts`):
  - Non-active direct servers are probed via `GET /api/health`, at most once per 30 s per server, with no overlapping probes, and paused while the document is hidden.
  - A server is skipped while the auth store marks it token-rejected or throttled. A 401/429 from a probe marks the store through `ApiClient`, which stops further probes.
  - Relay servers are not probed (their channel only exists while selected) and stay grey.
- The bottom Settings row stays and still opens server management. Its "name · version · status" text is hidden on desktop when tabs are present (the version moved to its tooltip) and kept in the mobile drawer.
- `EmptyState` moved out of `Workspace.tsx` to keep that file under 400 lines.
- Gates:
  - Frontend vitest passed 294 tests. New tests: `serverTabModel.test.ts`, `probeScheduler.test.ts` and `ServerTabs.test.tsx`.
  - Typecheck is clean and the build succeeds. No Rust changes.
- Visual check: headless Chromium against `vite preview` with a mocked API.
  - Covered: 4 to 8 servers, one relay and one unreachable, in dark and light at 1280px; the ⌄ menu; Cmd+2 to switch, then clicking back (restored the last session from cache); 412px drawer unchanged.
- Not verified:
  - A live daemon or relay.
  - Cmd+digit in the macOS WKWebView. Regular Chrome reserves Cmd/Ctrl+1..9 for its own tabs, so there the shortcut only works in the macOS app or other shells that pass it through.
- Skipped: an unread dot on other servers' tabs. The unread store only knows a server's sessions while it is open, so the dot would need per-server session polling.

## 2026-11-13 — Web UI: Automations (frontend only)

- Built against the agreed `/api/automations` contract. The daemon side is being written in parallel. This unit did not touch `crates/`.
- API: `api/automationTypes.ts` holds the wire types. `ApiClient` gained list/get/create/update/delete/run/runs/preview automation methods. `ApiError` now carries `code` and `detail` from `{error,message}` bodies. `SessionRecord.automation_id` was added.
- Pure logic, in `lib/automations/`:
  - `scheduleBuilder` / `scheduleParse`: Interval, Daily, Weekly, Monthly, Once and Custom cron, mapped to and from cron.
  - Active hours use whole hours, start inclusive and end exclusive: 30 minutes, 09–17, Mon–Fri becomes `*/30 9-16 * * 1-5`, and the UI shows that the last run starts at 16:30.
  - An unrestricted interval is saved as `{type:"interval"}`. Any cron the builder cannot reproduce opens as Custom cron.
  - Other modules: `days`, `zonedTime`, `windowSummary`, `ttl` (5 min–90 days, with presets), `nextRun` ("in 25 min · Fri 09:00"), `listState` (reducer plus `automation_*` socket events), `route` (`#/automations…`), `editorForm`, and `errors` (a 404/405 shows "Update the daemon to use automations").
- UI, in `components/automations/`:
  - List with a project filter, a pill for the last run status (links to its session), an enable switch and a "…" menu (Run now, Edit, Duplicate, Delete with a confirm).
  - Empty state with an example.
  - Detail page with settings, the prompt and recent runs.
  - Editor with the schedule builder, a searchable time-zone list, a live preview (300 ms debounce, next 5 runs in the schedule's zone and in local time), model picker, auto-delete TTL, enabled switch, and an Advanced section (overlap, catch-up, active dates, agent).
  - Shared `ui/Switch` and `ui/Segmented` primitives.
- Wiring:
  - The sidebar Automations item is on by default and stays highlighted while the view is open.
  - The view takes the main pane (full screen on phones).
  - Sessions created by a run show a clock badge in the sidebar and "Run of <name>" in the session header, which links back to the automation.
  - The list refreshes on socket events, on window focus and after a reconnect.
- Gates: `npm test` 52 files / 367 tests pass; `tsc -b` clean; `vite build` OK. Every file is under 1,000 lines (largest: `Workspace.tsx`, 421).
- Screenshots: headless Chromium against a mocked API (`/tmp/mc-shot/auto.cjs`). Covered list, empty, old-daemon, detail, editor in every schedule mode, edit, and a session with the run badge, in dark and light at 1280 and 412.
- Not verified: a live daemon (payload and event shapes are checked only against the contract and `mahcode-core` `AutomationUpdated`/`AutomationRun`), the relay transport, and Android.

## 2026-11-13 — Automations backend (daemon, MCP, agent tool, TUI approval)

- Design: `docs/plans/automations.md` (normative; deviations listed at its top). Guide: `docs/guides/automations.md`. README section + MCP tool table updated.
- Data: migration adds `automations`, `automation_runs` (pruned to 100/automation) and `sessions.automation_id` (read-only on `SessionRecord`). Project delete cascades automations; automation delete keeps produced sessions.
- Schedules (`automation_schedule.rs`, `automation_describe.rs`): cron (5-field, names, macros, IANA zone default = daemon zone, DST-correct via `croner =4.0.3` + `chrono-tz =0.10.4` + `iana-time-zone =0.1.65`), interval (≥300 s, epoch- or `start_at`-anchored), once (auto-disables), `active_from`/`active_until`, English `describe()`.
- Scheduler (`automation_runner.rs`): spawned/aborted with the daemon; ≤30 s sleep or soonest run, woken on changes; overlap skip, catch-up skip/run_once (>120 s late), next run strictly after now, orphaned `running` runs reconciled after restart. Runs create sessions via the shared `session_launch.rs` path now also used by MCP `create_session`/`send_message`.
- API: `/api/automations` CRUD, `/run`, `/runs`, `/preview` (`routes_automations.rs`); MCP tools `list/get/create/update/delete/run_automation`, `preview_schedule`; WS events `automation_updated`, `automation_run`.
- Agent tool `automations` (top-level sessions only): reads free; create/update/delete/run need per-call approval via new `PermissionCapability::Automation` + `PermissionRequest.detail` (never a persistent grant); refused in automation-produced sessions. TUI permission modal renders the detail with Approve once / Deny. Built-in `automations` skill + one manager-prompt line.
- Gates: `cargo check --workspace` OK; `cargo test --workspace` 1,665 passed / 0 failed (new: schedule/DST/describe, DB migration/CRUD/prune/cascade, validation, HTTP, MCP, scheduler tick, run status, agent-tool permission, skill/prompt, TUI modal); `cargo clippy --workspace -- -D warnings` clean; no `.rs` > 1,000 lines.
- Not verified: a live daemon end-to-end (real provider turn → `succeeded`), web frontend against the real daemon, relay transport.

## 2026-11-13 — Composer `@` mention picker (skills + agents), real `/api/agents`, local-zone "once" descriptions

- Root cause: the web composer never implemented `@` (only the `/` slash menu existed), and `GET /api/agents` was a stub that always returned `[]`. The TUI lists skills only on `@` (`app_skills.rs`, `mahcode_core::active_skill_mention`) and inserts `@<name> `; the daemon loads exactly those skill mentions (`SkillRegistry::selected_context`).
- Server (`routes_catalog.rs`, new): `GET /api/skills?project_id=|session_id=` → `[{name, description, source: builtin|user|project}]`; `GET /api/agents?project_id=|session_id=` → `[{name, description, source, model?, mode?}]` via `AgentRegistry::discover` (same discovery as dispatch). No prompts/bodies/paths are returned. Unknown project/session → 404, malformed session id → 400. Without a scope only user-level and built-in entries are listed. The old stub and its `routes::AgentInfo` were removed. Tests: `routes_catalog_tests.rs` (4).
- Frontend: `lib/mentions.ts` ports `active_skill_mention`, the TUI `filter_skills` ranking (prefix → substring → subsequence) and `@name ` insertion; `useMentionMenu.ts` + `MentionMenu.tsx` show a popup above the composer with Skills then Agents sections, ↑/↓, Enter/Tab insert, Esc close, tap/click select (focus stays in the textarea). The catalog reloads every time the popup opens, scoped by `session_id` so project-local skills/agents follow the session's project; it goes through `ApiClient`, so it works over the relay transport. Agent picks insert the same `@name` token (the model sees it; it is not a skill load unless a skill has that name). Tests: `lib/mentions.test.ts` (12), `http.automations.test.ts` catalog paths (1).
- Automations: a `once` schedule is now described in the daemon's local IANA zone (`describe_once`), e.g. "Once on 2026-11-13 at 21:14 (Europe/Helsinki)" instead of "(UTC)".
- Gates: `cargo check --workspace` OK; `cargo test --workspace` 1,668 passed / 0 failed; `cargo clippy --workspace -- -D warnings` clean; frontend `npm test` 53 files / 380 tests pass, `tsc -b` clean, `vite build` OK; no `.rs` > 1,000 lines.
- Not verified: live daemon/browser (not restarted), relay transport end to end, Android/macOS shells. No file mentions (the TUI has none and there is no file-listing endpoint).

## 2026-11-14 — Automations list polish (web): aligned header, intro, stats, grouped rows

- Header: `PaneHeader` (`components/automations/parts.tsx`) now centers its row in the same column as the page (`max-w-3xl`, editor `max-w-2xl`), so the title lines up with the cards; the title truncates and the actions wrapper never shrinks. "New automation" is icon-only (with `aria-label`) below `sm`. Shared `PAGE_COLUMN` used by list and detail.
- Intro (`ListIntro.tsx`, new): one-line subtitle plus a "How automations work" panel (Schedules / Runs / Auto-delete, and a hint to ask in chat or use the MCP tools). Always expanded in the empty state; collapsed behind a disclosure once there is ≥1 automation (viewer choice kept in `localStorage`, try/catch guarded).
- Stats row: active · paused · completed (when >0) · next run (soonest enabled) · failed in last 24h (from each automation's latest run; red when >0).
- Rows: grouped into Active / Paused / Completed sections; name + phase pill; project chip · schedule; "Next run: in 25 min (Today 09:00)", "Paused · turn on to resume" or, for a one-time automation that already ran, "Completed · ran Fri, Nov 13, 21:14"; "Last run 2h ago · Succeeded" with a status dot that opens the run's session. Whole row opens details (stretched button); switch labelled "Enabled". Detail page "Next run" row became "Status" using the same text.
- Logic in `lib/automations/overview.ts` (phase, stats, chips, row text, grouping, intro default) with `overview.test.ts` (8); `automations.test.tsx` extended (empty-state explainer, collapsed disclosure + stats, completed-once row, switch label).
- Gates: frontend `npm test` 54 files / 389 tests pass, `tsc -b` clean, `vite build` OK. Headless Chromium screenshots (mocked API) reviewed for list (empty, one completed once, mixed), detail, editor in dark/light at 1280, 900 and 412 (plus 1040 with the sidebar visible): no header clipping.
- Not verified: the reported clipping in the user's screenshot could not be reproduced at any tested width (likely the capture or a host-window quirk); the new centered header removes edge-anchored content either way. No daemon restart, install, or commit.

## 2026-11-14 — Session Overview card (web): MCP servers, changes, subagents

- Placement (`components/session/overview/SessionOverview.tsx`): when the session column fits the 768px transcript beside the card (≥1080px column; e.g. 1440 window with sidebar), a 264px card floats top-right in the gutter, outside the scroller so it stays put while scrolling. The transcript and composer get a right inset only when the centered gutter is too narrow, so the card never covers text. Collapse (chevron or ⋮ → Collapse) shrinks it to an "Overview" pill; remembered in `localStorage` (`mahcode.overview.collapsed`, try/catch guarded). Narrower columns (1100 window, docked telemetry panel) get a header button (`LayoutList`, dot when subagents run / an MCP server failed) opening the same card in the `Popover`; phones get the bottom sheet.
- Sections (`OverviewCard.tsx`, `McpSection.tsx`, `parts.tsx`; 13px rows, grey icons): **Changes** `+N −M` summed from completed, successful edit/write/patch diffs already in the transcript (memoized per tool card); click scrolls to the latest diff card and flashes it (`data-call-id` added to `DiffToolCard`). **Subagents** count badge + "N running" (spinner); expands to a list (running first); clicking an entry opens the existing read-only `SubagentOverlay`. **MCP servers** "x/y connected", up to 4 enabled servers (dot: connected green, connecting/needs-trust amber, failed red, disabled grey; tool count or state muted), "See all (N)" expands inline to every server incl. disabled/shadowed; clicking a server shows its full status/error and config source. Footer: model name + context ring/percent.
- Data: new `ApiClient.listSessionMcp` → existing `GET /api/sessions/{id}/mcp` (`McpServerStatus {name, source, status}` in `api/types.ts`). That endpoint re-runs discovery and connects every enabled server (spawns stdio servers) per call, so `useSessionMcp` does **not** poll every 30s: it loads on session switch (per server+session cache), on Refresh, and on tab re-focus when older than 5 min. No WS event carries MCP status. Endpoint has no transport or tool names, so the card shows source and tool count instead. No Rust changes.
- Logic in `session/overviewModel.ts` (status mapping, compact/see-all view, change totals, subagent entries, floating/popover mode, inset, collapse persistence) with `overviewModel.test.ts` (12) and `OverviewCard.test.tsx` (2).
- Gates: frontend `npm test` 56 files / 403 tests pass, `tsc -b` clean, `vite build` OK. Headless Chromium (mocked API, `/tmp/mc-shot/overview.cjs`) reviewed at 1440 (card, see-all with error detail, subagent list, collapsed pill, ⋮ menu, MCP loading), 1100 (popover; plus subagents open) and 412 (sheet; see-all), dark + light; scripted check that Changes flashes the latest diff card and a subagent entry opens the overlay.
- Not verified: live daemon (MCP discovery latency/real status strings beyond the Rust source), relay transport, Android/macOS shells. No daemon restart, install, or commit.

## 2026-11-15 — Stop really stops: shared `stop_session` (MCP / HTTP / websocket)

- Bug: `docs/tasks/mcp-cancel-does-not-stop-session.md`. Root causes A–D confirmed in code: MCP cancel set no stop latch; queued turns (MCP `send_message`, web sends) waited on `turn_lock` and ran after each cancel (also why the web Stop button needed many clicks); child runners in `child_controls` were never cancelled; stopped children were saved `faulted` and no `SessionStatusChanged` reached the UI (Overview spinner stuck).
- `session_stop.rs` (new): `begin_stop` (sync: latch on requested session, bump turn epoch for the whole tree, fire tokens) + `finish_stop` (cancel active child runners in the subtree, 5 s cap, settle leftover `running` rows to idle/`cancelled`, publish `SessionStatusChanged`). `cancel_tree` moved here; delete reuses it. MCP `debug_cancel_subagent` (now async, returns `sessions`), HTTP cancel and ws interrupt route through it.
- Turn epoch: `db_turn_epoch.rs` + `turn_queue.rs`; tickets taken before spawning/waiting; a turn queued before a stop is dropped (no run, latch kept, info log, `ErrorOccurred` "Discarded N queued message(s)", ack still sent). `dispatch_compact` epoch-gated; `background_reaction` re-checks the latch after the lock.
- Agent crate: stopped children complete with outcome `cancelled` (Idle + `last_outcome`) instead of `Faulted`; monitor publishes terminal child status. Frontend `session/reducer.ts` applies terminal child status events to the subagent card.
- Tests: `session_stop_tests.rs` (doc checks a–e, HTTP cancel discards queue, leftover rows settled), watchdog stop-during-lock test, MCP cancel test extended, 5 reducer vitest cases. Gates: check/test (server 423)/clippy -D warnings clean; no .rs > 1000; frontend tsc + vitest (415) pass.
- Known gaps: tiny pre-existing race before a turn registers its token; a web client that missed the child status event while disconnected can keep a running mark until reload; MCP `send_message` to a busy session still queues rather than steers.

## 2026-11-15 — Shell tool: cancel/timeout kills the whole process group

- Live check of the stop fix showed a cancelled turn's `sh -c` loop kept running ~90 s: the runner drops the tool future on cancel and the child had no `kill_on_drop` / process group; explicit kill paths only killed `sh`.
- `mahcode-tools/src/process_group.rs` (new): `ProcessGroupGuard` — SIGKILL to the group on drop; `terminate()` = SIGTERM, 2 s grace, SIGKILL, reap. `shell.rs` spawns in its own group (`process_group(0)`) with `kill_on_drop(true)`; cancel/timeout/error paths use `terminate`; read loop re-checks cancel every 10 ms and drains pipes itself. Normal exit leaves detached background jobs alone (old behaviour). `libc` added (unix).
- Tests: 4 new in `shell_tests.rs` (drop, ctx cancel, timeout kill grandchild; normal capture). Gates: check, tools+agent tests, clippy -D warnings clean.

## 2026-11-15 — MCP `send_message` steers a busy session

- Before: `send_message` to a busy session queued a separate turn behind the lock, so orchestrator corrections arrived late, one turn each. The websocket already steered via `active_steers`.
- `session_steer.rs` (new): shared `begin_steer` (sync) + `PendingSteer::finish()` (async) → `SteerOutcome {Accepted, NoActiveTurn, Rejected}`; replay of already-persisted id counts Accepted; refuses hand-over to a turn whose token already fired, and persistence after a stop (latch kept). ws.rs Steer uses it (same client messages).
- `mcp_send_message.rs` (new): `mode` = `auto` (default: steer if busy, else new turn) | `steer` (error if idle) | `queue` (old). Response `delivery` = `steered|started|queued`. Steer not taken by the turn falls back to a new turn with the same message_id. Queue ticket taken before hand-over, so a stop discards pending steers too.
- Tests: `session_steer_tests.rs` (7), `mcp_send_message_tests.rs` (7). Gates: check, test (server lib 437), clippy -D warnings clean; no .rs > 1000. Docs: mcp-interoperability.md "Sending to a busy session", session-api.md.
- Gaps: wait=false steer fallback is in-memory (lost if daemon restarts before the turn takes it); steering only for top-level sessions; HTTP v1 messages endpoint still 409 when busy (documented).

## 2026-11-15 — External engine history sync & steering fix (Phase 11 Unit 6)

- Problem 1: History wasn't pulled after restart for sessions using external engines (e.g. Antigravity `agy`). Tool calls, thinking traces, and assistant messages were streamed live over websocket events but never inserted into SQLite `tool_calls` table; and if a turn was stopped, cancelled, or the app restarted, `messages` in SQLite had only user prompts.
- Problem 2: Steering an active external turn failed or became stuck in `Queued` because the steer handler did not pass the persisted `steer.id` when dispatching the follow-up turn, leading to turn drop and lock contention.
- Solutions:
  - `antigravity_history.rs` (new): Implemented `sync_antigravity_history` to parse `~/.gemini/antigravity-cli/brain/<conv_id>/.system_generated/logs/transcript.jsonl`. Reads user turns, planner responses, thinking traces, and pairs tool calls with generic outputs; hydrates missing assistant messages and `ToolCallRecord`s into SQLite `messages` and `tool_calls`.
  - `routes_messages.rs`: `GET /api/sessions/:id/messages` automatically triggers `sync_antigravity_history` when loading an external session (`agy:<conv_id>`), restoring past transcripts seamlessly.
  - `dispatch_external.rs`: Added live SQLite persistence of `ToolCallRecord`s on `ToolStarted` and `ToolCompleted` so history is durable in real time; fixed steering handoff to pass `Some(steer.id)` to `dispatch_turn_with_message_id`, cleanly executing the steer instruction without lock contention or duplicated messages.
- Tests & Verification:
  - Added unit tests in `antigravity_history_tests.rs` (single-turn parsing, multi-turn parsing, database hydration).
  - All 450 `mahcode-server` tests passed.
  - Full workspace tests: `mahcode-agent` (175), `mahcode-cli` (208), `mahcode-server` (450), `mahcode-tui` (598) — all passed.
  - Full frontend tests: all 57 test files, 420 tests passed.
  - File length check: all files strictly < 1,000 lines.
  - Gates: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings` all clean with zero warnings.

## 2026-11-15 — Provider-agnostic model discovery & reasoning effort integration (Phase 11 Unit 7)

- Dynamic model capability discovery without hardcoded names:
  - `crates/mahcode-provider/src/model_registry.rs`: Reads OpenCode model cache (`~/.cache/opencode/models.json`) and parses provider definitions. Exposes `DiscoveredModel` with reasoning effort metadata.
  - `crates/mahcode-server/src/routes_models.rs`: Exposes `reasoning: bool` and `reasoning_efforts: Vec<String>` on `/api/models`.
  - `crates/mahcode-provider/src/dispatch_provider.rs`: Bridges user-selected `ThinkingConfig` to underlying provider options (OpenAI/Gemini/Anthropic).
  - Frontend `ModelPicker.tsx` & `ReasoningPicker.tsx`: Separates base model selection from reasoning effort levels, displaying dedicated controls and provider icons.
- Gates: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, vitest all passed.

## 2026-11-15 — Untruncated external history hydration & subagent tracking (Phase 11 Unit 8)

- Problem 1: Compact `transcript.jsonl` truncates tool outputs and planner content with `truncated_fields`, causing assistant messages on external sessions to hydrate as empty text `""`. Timestamps taken from turn start sorted empty responses before earlier assistant messages.
- Problem 2: External engine subagents (e.g. Antigravity's `invoke_subagent` and Claude Code's `Agent`/`Task`) were ignored by the frontend subagent tracker, showing "Subagents None" in the Overview sidebar instead of live subagent cards.
- Solutions:
  - `antigravity_history.rs`: Prefers `transcript_full.jsonl` when available so all content and tool execution outputs are untruncated; records `completed_at` timestamp on `ParsedTurn` and uses it for `assistant.created_at` to guarantee strictly monotonic chronological ordering in SQLite.
  - `db.rs`: Added `update_message_content` to update existing empty or truncated message rows with final content, thinking, and completed timestamp.
  - `frontend/src/session/state.ts` & `frontend/src/components/session/tools/subagent.ts`: Added `invoke_subagent`, `Agent`, and `Task` to `SUBAGENT_TOOLS`. Enhanced `backgroundChildId` to extract `conversationId` and UUID patterns from external outputs. Enabled click-to-open subagent overlay inspector.
- Tests & Verification:
  - `antigravity_history_tests.rs`: Single-turn and multi-turn tests passing.
  - `cargo check --workspace` clean.
  - `cargo test --workspace` all passed.
  - `cargo clippy --workspace -- -D warnings` zero warnings.
  - Frontend vitest: all 57 test files, 420 tests passing.
  - Line count check: `db.rs` (982), `antigravity_history.rs` (259), `state.ts` (173), `subagent.ts` (76) — all strictly < 1,000 lines.

## 2026-11-15 — Model selector focus, reasoning picker keyboard UX & active subagent working status (Phase 11 Unit 9)

- Problem 1: Opening the model selector focused the search input and trapped the cursor rather than focusing the models list, requiring extra clicks and preventing immediate arrow navigation or Enter selection.
- Problem 2: When an external session had background subagents actively executing (`activeSubagents > 0`), the header displayed `Idle` because the parent turn had completed, misleading the user into thinking the session was dead or stopped.
- Solutions:
  - `ModelPicker.tsx`: On popover open, immediately focuses and scrolls into view the currently selected model option (or first option). ArrowUp/ArrowDown navigates models; Enter chooses the active model. Typing printable characters seamlessly routes to the search input. Pressing Enter in the search input picks the first filtered match.
  - `ReasoningPicker.tsx`: Added option auto-focus on open and ArrowUp/Down/Enter keyboard navigation.
  - `SessionHeader.tsx`: Changed status indicator to display `Working` with active accent pulse dot whenever `running || activeSubagents > 0`, displaying `Working (N subagents)` when background subagents are active instead of `Idle`.
  - Added unit test suite `ModelPicker.test.tsx` (4 tests).
- Gates: `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, vitest (58 test files, 424 tests) all passing. All files < 1,000 lines.

## 2026-11-15 — Smart session auto-naming & subagent extraction across external engines (Phase 11 Unit 10)

- Problem 1: Session auto-naming produced broken cut-off sentences (e.g. `now that's probably a wirellm bug right? whh doesn`) because it sliced the first 50 characters of user prompt mid-word, and for external engines (Antigravity/Claude), background auto-titling was skipped entirely.
- Problem 2: Subagents from external engines weren't displayed in the transcript or subagent cards after hydration because `agentFromArgs` in `hydrate.ts` assumed arguments were pre-parsed objects rather than JSON strings and only looked for lowercase `agent`/`name` rather than `Role`/`role`, and `backgroundChildId` required JSON rather than raw UUIDs.
- Solutions:
  - `session_titler.rs` (new): Implemented `smart_provisional_title` to clean leading XML tags, strip conversational fillers, omit stop words, truncate strictly at word boundaries, and title-case. Added `spawn_auto_title_task` supporting both external `agy` one-shot titling and standard LLM streaming to persist concise 3-5 word titles to SQLite and emit `SessionRenamed`.
  - `dispatch.rs`: Integrated `smart_provisional_title` and wired `spawn_auto_title_task` for external Antigravity sessions as well as standard provider sessions.
  - `frontend/src/session/hydrate.ts`: Updated `agentFromArgs` to use `parseArgs` (handling stringified JSON) and recognize `Role`, `role`, `TypeName`, `type_name`.
  - `frontend/src/session/state.ts`: Added UUID fallback regex in `backgroundChildId` so external subagent IDs are extracted from free-form text.
- Tests & Verification:
  - Added unit test suite `session_titler_tests.rs` (single-case filler stripping, boundary truncation, title-casing).
  - All 453 `mahcode-server` tests passed.
  - Full frontend vitest (58 test files, 424 tests) passed.
  - All files strictly < 1,000 lines.
  - Gates: `cargo check --workspace`, `cargo clippy --workspace -- -D warnings` clean with zero warnings.

## 2026-11-15 — OpenCode Go model selection, reasoning capabilities & cache parsing (Phase 11 Unit 11)

- Problem: OpenCode Go requests failed with `model 'opencode-go/glm-5.3-flash-medium' is not configured` when reasoning models were dispatched. OpenCode models.json cache failed to deserialize because `sarvam-30b` had `null` elements in `reasoning_options.values`.
- Solutions:
  - `crates/mahcode-server/src/routes.rs`: Added `strip_model_effort_suffix` to strip `-high`, `-low`, `-medium`, `-xhigh`, `-max`, `-none` as well as `#` and `:` delimiters before checking provider model registry.
  - `crates/mahcode-provider/src/model_catalog.rs`: Updated `OpenAiModelCapabilities` to parse structured `reasoning: { "supported": true, "effort": [...] }` returned by OpenCode Go.
  - `crates/mahcode-provider/src/model_registry.rs`: Adjusted `RawReasoningOption` values to `Vec<Option<String>>` to parse `models.json` gracefully without failing on nulls.
- Gates: `cargo check --workspace`, `cargo test --workspace` (1,300+ tests), `cargo clippy --workspace --all-targets -- -D warnings` zero warnings.

## 2026-11-15 — Instant single-click selection, catalog polling & reasoning fallback (Phase 11 Unit 12)

- Problem: Model picker options required double-clicking due to input focus loss / blur cancellation. Models without remote effort tags failed to show reasoning pickers.
- Solutions:
  - `frontend/src/lib/models.ts`: Added reasoning capability fallbacks for known families (`glm-5.3*`, `deepseek-v4*`, `kimi-k3*`, `gemini-3.8*`, etc.).
  - `frontend/src/components/session/ModelPicker.tsx`: Added pointerdown and focus trap protection.
  - `frontend/src/session/useWorkspaceData.ts`: Added automatic model catalog polling (on reconnect, tab visibility change, and periodic intervals).
- Gates: Vitest (58 test files, 424 tests passing), all files < 1,000 lines.

## 2026-11-15 — Cross-engine model switching (DeepSeek <-> Antigravity) & Android deployment (Phase 11 Unit 14)

- Problem 1: Switching from Antigravity back to DeepSeek or other native models failed because `is_antigravity` routed purely on `session_record.agent` or previous `session_record.selected_model`, forcing `agy` to attempt executing non-Antigravity models.
- Problem 2: Switching from DeepSeek to Antigravity resulted in AG having zero memory of the prior session messages because `agy` was invoked on a fresh conversation without the preceding SQLite message history.
- Problem 3: Mobile phone was connected in transfer/debugging mode and needed the latest build with single-click selection, reasoning pickers, and model switching deployed.
- Solutions:
  - `crates/mahcode-server/src/dispatch.rs`: Decoupled `is_antigravity` to prioritize the turn's requested model (`requested_model.starts_with("antigravity")`). If a native model is requested on an existing Antigravity session, it routes cleanly to `SessionRunner` and updates `selected_model` in SQLite.
  - `crates/mahcode-server/src/dispatch_external.rs`: When switching to Antigravity for the first time in a session (`existing_conv_id.is_none()`), queries `state.db.list_messages(&session_id)` and injects the preceding conversation turns into the prompt preamble so AG immediately has full awareness of the conversation.
  - `dispatch_external.rs`: Fixed reasoning effort formatting for Antigravity models (`model:effort` and `model#effort` -> `model-effort`) matching `agy models` CLI syntax.
  - `frontend/android`: Synced web assets via `npx cap sync android` and installed debug build `app-debug.apk` directly to connected Samsung phone (`SM-S928B - 17`) via `./gradlew installDebug`.
  - Re-installed native macOS client (`/Applications/mahcode.app`) and restarted local daemon on port 4040.
- Gates:
  - `cargo check --workspace` clean (0 errors).
  - `cargo test --workspace` (1,300+ tests passed).
  - `cargo clippy --workspace --all-targets -- -D warnings` zero warnings.
  - Vitest: 58 test files, 424 tests passed.
  - File length caps: all `.rs` files strictly < 1,000 lines.
  - Installed binary verified: `command -v mc` -> `/Users/nc/.local/bin/mc`.




