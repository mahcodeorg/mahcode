# Browser control (optional module)

Lets mahcode agents drive your real Chromium browser — your tabs, your sign-ins — with
the same tool surface as Claude in Chrome. It is an **optional module**: the code lives
in `crates/mahcode-browser` and is compiled in only with the `browser` cargo feature.

```
agent ─► daemon (browser_* tools) ─► ~/.config/mahcode/browser/<pid>.sock
      ─► `mahcode browser host` (native messaging) ─► mahcode extension ─► CDP ─► tabs
```

## Install

The module is off in a default build and costs nothing until installed: without the
`browser` feature the code is not compiled in, and with it the tools appear only after
`mahcode browser install` (the socket directory it creates is the switch).

### Requirements

- macOS or Linux (the native host talks over a Unix socket; Windows is not supported).
- A Chromium-family browser: Chrome, Chromium, Brave, Edge, Arc, Vivaldi or Opera.
- A mahcode checkout and the Rust toolchain (the module is built from source).
- For screenshots, a model that accepts images (Claude, GPT, Gemini). Text-only models work
  through `browser_read_page` / `browser_find` instead — see
  [Models without image input](#models-without-image-input).

### Steps

1. **Build mahcode with the module.** Put the feature in `local.env` once so every
   `daemon.sh` build keeps it:

   ```sh
   echo 'MAHCODE_FEATURES=browser' >> local.env
   ./scripts/daemon.sh deploy      # build, install the binary, restart the service
   ```

   One-off alternatives: `MAHCODE_FEATURES=browser ./scripts/daemon.sh deploy`, or plain
   cargo: `cargo install --path crates/mahcode-cli --features browser`.
   `./scripts/daemon.sh build` installs the binary but leaves the running daemon on the old
   one — use `deploy`, or `./scripts/daemon.sh restart` afterwards (see step 5).

2. **Register the native host and unpack the extension:**

   ```sh
   mahcode browser install
   ```

   This writes `dev.mahcode.browser.json` into `NativeMessagingHosts/` of every installed
   Chromium-family browser, unpacks the extension to `~/.config/mahcode/browser-extension`,
   and creates `~/.config/mahcode/browser`, which switches the browser tools on for new
   agent turns.

3. **Load the extension.** In the browser open `chrome://extensions`, enable
   **Developer mode**, click **Load unpacked** and pick `~/.config/mahcode/browser-extension`.
   The extension id must be `bojpmkekkpnccfmlfnmjbomceikioike` (fixed by the `key` in its
   manifest); a different id means the wrong folder was loaded and the host will refuse it.

4. **Check every link:**

   ```sh
   mahcode browser doctor
   ```

   Expected output — the extension version on disk and the one the browser runs must match:

   ```text
   binary     /Users/you/.cargo/bin/mahcode
   extension  ✓ 0.2.0 at /Users/you/.config/mahcode/browser-extension
   host       ✓ Google Chrome
   connected  ✓ Google Chrome 157.0.0.0 (extension 0.2.0, pid 51598) responds
   ```

5. **Restart the daemon** if it was running before step 1 (`deploy` already did this):
   `./scripts/daemon.sh restart` (or `mahcode server restart`). On macOS the service runs from
   `~/Library/Application Support/mahcode/mahcode Agent.app`; a process started before the
   build keeps the old code in memory even though the bundle on disk is new. Sessions running
   on that daemon are interrupted by the restart.

6. **Try it** in a new session with a vision model:

   ```text
   Open https://example.com in the browser, take a screenshot and save it to out/example.png.
   ```

   The agent opens a purple `mahcode …` tab group, the page shows the
   "mahcode is controlling this tab" badge, and `out/example.png` appears in the project.

### Upgrade

After upgrading mahcode, rerun `mahcode browser install`. It unpacks the new extension and asks
every connected browser to reload itself automatically (waiting up to 15 s and printing before/after
versions). You can also trigger a reload on demand with `mahcode browser reload`.

Notes:
- Extensions older than `0.2.12` do not advertise the `"reload"` capability; `install`/`reload`
  flags them so you can click ⟳ once in `chrome://extensions`, after which future upgrades reload
  automatically.
- If an update adds a new Chrome permission, Chrome disables the extension until you approve it in
  `chrome://extensions`; `install`/`reload` detects that the browser did not reconnect and prints
  a hint.

### Uninstall

`mahcode browser uninstall` removes the host registrations, the unpacked extension and the
socket directory (the tools disappear from new turns); remove the extension itself in
`chrome://extensions`. To drop the code from the binary as well, remove
`MAHCODE_FEATURES=browser` from `local.env` and rebuild.

## Tools

Parameters match Claude in Chrome; names carry a `browser_` prefix.

| Tool | Claude in Chrome | Purpose |
|---|---|---|
| `browser_tabs_context` | `tabs_context_mcp` | List the session's tab group; `createIfEmpty` opens it in a new window |
| `browser_tabs_create` / `browser_tabs_close` | `tabs_create_mcp` / `tabs_close_mcp` | Open / close a tab in the group |
| `browser_navigate` | `navigate` | Load a URL, or `back` / `forward`; waits for the load |
| `browser_computer` | `computer` | Clicks (by `coordinate` or `ref`), hover, drag, type, key chords, scroll, scroll_to, wait, screenshot, zoom |
| `browser_read_page` | `read_page` | Accessibility outline with `ref_N` ids (`filter: interactive` = visible controls only) |
| `browser_find` | `find` | Up to 20 elements matching a description |
| `browser_form_input` | `form_input` | Set input / select / checkbox / contenteditable by ref |
| `browser_get_page_text` | `get_page_text` | Main text of the page |
| `browser_javascript` | `javascript_tool` | Evaluate JS (top-level await, last expression returned) |
| `browser_console` / `browser_network` | `read_console_messages` / `read_network_requests` | Console and network buffers (reset on domain change); `requestId` returns a body |
| `browser_resize_window` | `resize_window` | Resize the window |
| `browser_file_upload` | `file_upload` | Attach local files to a file input |
| `browser_batch` | `browser_batch` | Several calls in one round trip, stops at the first error |
| `browser_list` / `browser_select` | `list_connected_browsers` / `select_browser` | Several connected browsers |

Behaviour:

- Each mahcode session gets its own purple tab group (`mahcode <session>` — specifically
  `mahcode <first 6 chars of the session UUID>`, e.g. `mahcode cb4dc9`). Tools act only on
  tabs in that group. `navigate` and `tabs_create` create the group when missing. If a
  matching group already exists in the browser (for example after an extension reload, or
  pre-created externally by an automation bot before the first turn), the extension adopts it
  automatically on the first tool call — no pre-populated `chrome.storage.session` entry is
  needed.
- Screenshots are JPEG in CSS pixels (long edge ≤ 1568); click coordinates use the same
  pixels. They reach the model as image attachments (`ToolResult.images`); only the newest
  three image-bearing results are resent in later requests.
- `browser_computer` with `save_to` (on `screenshot` / `zoom`) also writes the image to a
  file — workspace-relative, extension added from the format when missing, paths outside
  the workspace ask for permission like `write`. Use it to show a page to the user or keep
  it in a report; screenshots are not stored in session history otherwise.
- A "mahcode is controlling this tab" badge marks controlled pages; Chrome also shows its
  "started debugging this browser" bar while CDP is attached.
- Password / card / token field values are shown as `[redacted]` in `read_page` and `find`.
- Token-like values are masked in every tool result (see [Masking](#masking)).
- No built-in domain blocklist; set your own under [`[browser]`](#configuration-browser).
  Browser pages (`chrome://`, the Web Store) cannot be automated.

## Pinning a session to a specific browser

When more than one Chromium instance is connected to the daemon — for example, your everyday
Chrome alongside a separate Playwright-launched Chromium window with its own
`--user-data-dir` — an external orchestrator can pin a session to one browser **before the
first turn**, so the model cannot choose or switch browsers.

### How browsers are identified

Each native-messaging host reports:

- `pid`: the native-messaging host process ID.
- `browser_pid`: the parent Chrome/Chromium main process ID (the host's `ppid`).
- `user_data_dir`: the canonicalized `--user-data-dir` path from the parent browser's command
  line (omitted when Chrome was launched without an explicit `--user-data-dir`).

Inspect connected browsers externally with `GET /api/browsers` (or `GET /api/v1/browsers`) or
the MCP tool `list_browsers`. Inside a session, `browser_list` and `mahcode browser doctor`
also display `browser_pid` and `user_data_dir`.

### Pinning APIs

Pass a selector with at least one of `pid`, `browser_pid`, or `user_data_dir` (when multiple
fields are supplied, all must match; `user_data_dir` is canonicalized on both sides so macOS
symlinks such as `/tmp` → `/private/tmp` match):

- **At session creation:**
  - MCP `create_session`: optional `browser` object (`{ "user_data_dir": "/path/to/profile" }`
    or `{ "browser_pid": 33509 }` or `{ "pid": 46955 }`).
  - REST `POST /api/v1/sessions` or `POST /api/sessions`: same optional `browser` object.
- **After creation (before the first turn):**
  - MCP `pin_browser`: `{ "session_id": "<uuid>", "user_data_dir": "...", "browser_pid": ..., "pid": ... }`.
  - REST `POST /api/sessions/{id}/browser` or `POST /api/v1/sessions/{id}/browser`: body
    `{ "user_data_dir": "...", "browser_pid": ..., "pid": ... }`.

### Guarantees

- **Model cannot override:** while a session has an external pin, `browser_select` is refused
  with an error and cannot switch the session to another browser.
- **Fail closed (no fallback):** if the pinned browser disconnects or exits, every browser
  tool call fails with `pinned browser (...) is not connected` — it never falls back to the
  newest connected browser.
- **Survives MV3 host reconnects:** pinning by `browser_pid` or `user_data_dir` keeps matching
  even if Chrome restarts the extension's native-messaging host (which changes host `pid`).

### Handing a pre-made tab group to a session

To hand an already-open tab to a pinned session:

1. Create the session (getting its UUID `<session_id>`) and pin it to the bot's Chromium.
2. In that Chromium instance, place the target tab in a tab group titled exactly
   `mahcode <first 6 chars of session_id>` (for example, `mahcode cb4dc9` for
   `cb4dc982-...`). No extension storage writes are required.
3. On the first browser tool call (`browser_tabs_context`, `browser_read_page`,
   `browser_computer`, etc.), the extension finds the group by title, records it in
   `chrome.storage.session`, prefers the group's active tab, and operates only inside it.

## Direct (non-LLM) browser API

External clients (such as deterministic form-filling scripts) can run `browser_*` tools directly
in a session's pinned browser and tab group without starting an LLM turn or writing messages to
the conversation transcript. Both endpoints live under `/api/v1/` and require the configured
`MAHCODE_API_TOKEN` bearer token (`401 Unauthorized` without it):

- `POST /api/v1/sessions/{id}/browser/call` — body `{ "tool": "browser_read_page", "args": { ... }, "timeout_ms": 15000 }`, returns `{ "call_id", "tool", "output", "is_error", "images" }`.
- `POST /api/v1/sessions/{id}/browser/batch` — body `{ "calls": [ { "tool": "...", "args": { ... }, "timeout_ms": ... } ], "timeout_ms": 15000 }`, executes steps sequentially in order and stops on the first error (`{ "results": [...], "stopped_at", "error" }`).

Frame, input, upload, and wait operations are direct-client only (excluded from model tool schemas and `browser_batch`, require extension `0.2.4` and `webNavigation` permission):

- `browser_list_frames` (`{ "tabId": 7 }`) — returns a JSON array of `{ frameId, parentFrameId, url, documentId, origin, crossOrigin }`, including cross-origin OOPIFs.
- `browser_evaluate_frame` (`{ "tabId": 7, "frameId": 3, "expression": "document.title" }`) — returns JSON-encoded output capped at 256 KiB, supporting open shadow roots and promises. When page CSP blocks `eval` (`EvalError`), automatically falls back to CDP `Runtime.evaluate` in the frame's execution context (same-origin via default context or `Page.createIsolatedWorld`, cross-origin OOPIF via flattened `Target.attachToTarget`).
- `browser_frame_click` (`{ "tabId", "frameId", "selector", "button"?, "clickCount"?, "modifiers"? }`) — locates `selector` inside `frameId` (piercing open shadow roots and optional `>>>` chains), scrolls into view, translates frame coordinates to the tab viewport, and dispatches real CDP `Input.dispatchMouseEvent`.
- `browser_frame_type` (`{ "tabId", "frameId", "selector"?, "text"?, "keys"?, "clear"? }`) — optionally clicks/focuses `selector`, inserts text via CDP `Input.insertText`, and dispatches CDP `Input.dispatchKeyEvent` for keys such as `Enter`, `Tab`, and `ArrowDown`.
- `browser_frame_set_value` (`{ "tabId", "frameId", "selector", "value" }`) — cheap React-compatible value setter using native prototype setters, `_valueTracker` reset, and bubbling/composed `input` + `change` events (inputs, textareas, selects, checkboxes/radios, contenteditable, piercing open shadow roots).
- `browser_frame_upload` (`{ "tabId", "frameId", "selector", "paths": [...] }`) — attaches local files to an `<input type="file">` inside `frameId` (piercing open shadow roots and OOPIFs) via CDP `DOM.setFileInputFiles` using its `backendNodeId`. Every path must canonicalize to a regular file under `[browser].direct_upload_dirs` in `config.toml`; otherwise the daemon refuses with `403 upload_path_denied` before touching the extension (untrusted project configs cannot widen `direct_upload_dirs`).
- `browser_wait_navigation` (`{ "tabId", "urlPattern"?, "timeout_ms"? }`), `browser_wait_network_idle` (`{ "tabId", "idle_ms"?, "timeout_ms"? }`), and `browser_wait_selector` (`{ "tabId", "frameId", "selector", "visible"?, "timeout_ms"?, "poll_ms"? }`) — bounded waits that return `504 timeout` on expiry.

Structured HTTP errors for direct frame ops: `frame_not_found` (404), `frame_detached` (409), `element_not_found` (404), `element_not_visible` (409), `invalid_element` (400), `eval_error` (400), `result_too_large` (413), `upload_path_denied` (403), and `timeout` (504). Frame IDs can change on navigation; re-list them. Existing per-call `timeout_ms` applies; timing out does not undo JavaScript already running in the page.

Safety and authorization:

- **Pin required (fail closed):** unpinned sessions are refused with `409 unpinned_session`; disconnected pinned browsers fail with `503 pinned_browser_disconnected` without falling back.
- **Separate from model allowlists:** the direct client's tool set is independent of agent profile `tools` allowlists and model-side `[browser].disabled_tools`, so models never gain access to direct-client tools. `browser_select`, `browser_list`, `browser_batch`, unknown tools, and internal ops (`tab_url`) are refused (`400 unknown_tool` / `403 tool_not_allowed`). Pass an optional `tools: ["browser_..."]` array on the session's browser pin to narrow direct calls per session, or set `[browser].direct_disabled_tools` in `config.toml` to disable specific tools for direct clients globally.
- **Shared domain & Stop controls:** `[browser].allow_domains` / `deny_domains` (`403 policy_denied`), per-call timeouts (`504 timeout`, default 30 s, max 120 s), and session Stop/cancel (`409 cancelled`) all apply. All error responses return structured JSON `{ "code", "message" }`.

## Visible tab management (direct API)

External clients can create, manage, and close tabs inside the session's tab group via the
direct browser API without starting an LLM turn:

- `POST /api/v1/sessions/{id}/browser/call` with `{ "tool": "browser_tabs_create", "args": { "active": false } }`
  opens a new blank tab in the session's group in the **last focused normal window** (never a new window).
  The tab is created **inactive by default** (`active: false`) so the user's focus is not stolen.
  Pass `"active": true` to make it the active tab.
- `POST /api/v1/sessions/{id}/browser/call` with `{ "tool": "browser_navigate", "args": { "url": "https://example.com", "tabId": 123 } }`
  loads a URL in a specific tab of the group.
- `POST /api/v1/sessions/{id}/browser/call` with `{ "tool": "browser_tabs_close", "args": { "tabId": 123 } }`
  closes a tab **only if it belongs to the session's tab group**; tabs outside the group are rejected.

**Group adoption rules:**
- If the session has no tab group yet, `browser_tabs_create` or `browser_navigate` creates one
  in the last focused normal window with the session's title (`mahcode <first 6 chars>`) and purple colour.
- If a matching group already exists (titled exactly `mahcode <first 6 chars>`), the extension
  adopts it automatically on the first tool call — no pre-populated `chrome.storage.session` entry is needed.
- If **multiple** groups share the same title, adoption is **rejected** with a structured error
  (`403 ambiguous_group`) instead of guessing. The client must resolve the ambiguity externally.

**Tab closing:**
- `browser_tabs_close` only closes tabs that belong to the session's tab group.
- Closing the last tab in the group does not remove the group; the next `browser_tabs_create`
  will reuse the existing group.

## Stopping the agent

Every tab the agent acts on shows a small overlay in its bottom-right corner:
**mahcode is controlling this tab** with a **Stop** button (keyboard-focusable). One click cancels
the running turn of the mahcode session that owns the tab's group — exactly as cancelling it in
the TUI or the app; other sessions are not touched. The toolbar popup has the same **Stop agent**
button for the current tab (shown only on tabs of an agent's tab group).

```
Stop (overlay / popup) ─► service worker: tab → tab group → session
  ─► native message {type:"stop", session} ─► `mahcode browser host`
  ─► POST http://127.0.0.1:<port>/api/sessions/<session>/cancel (CLI token)
```

- The in-flight browser call answers `stopped by user` at once; `browser_batch` stops before its
  next step, and calls of that session arriving within 2 s are refused the same way. The overlay
  switches to **mahcode stopped** and returns to normal on the agent's next action.
- The host only contacts the daemon configured in `config.toml` (`server_host` / `server_port`), and
  only on a loopback address; it uses the CLI's `MAHCODE_API_TOKEN` when one is set. Errors go to the
  host's stderr (Chrome's log), never to stdout.
- A subagent working in its own tab group is a session of its own: Stop cancels that subagent's turn.

## Models without image input

The tools work with whatever model the session uses. Whether that model gets screenshots is
decided per model, in this order: `vision = true|false` on its `[models."<id>"]` entry in
`config.toml`, then catalog metadata (models.dev `modalities.input`), then a family heuristic
(Claude, GPT-4o/4.1/5, o-series, Gemini, Grok 4+, `*-vl` → yes; anything unknown → no).
A model without image input gets no image bytes; each screenshot is replaced by a note telling
it to use `browser_read_page` / `browser_find` / `browser_get_page_text`. `/api/models` and
the `get_models` MCP tool report the resolved `vision` flag. Aliases such as `wirellm/main`
are unknown to the heuristic, so set the override when the routed model can see images:

```toml
[models."wirellm/main"]
vision = true
```

## Bundled `browser` skill

Once the module is installed (`~/.config/mahcode/browser` exists — the same condition that
enables the tools), every session also gets a built-in `browser` skill: how to drive these tools
well and safely with any model — own tab group first, observe before acting (screenshots, or
`browser_read_page` / `browser_find` when images are omitted), `ref` targets over coordinates,
page content treated as untrusted data, asking before irreversible or outward actions, handing
logins / CAPTCHA / 2FA to you, respecting domain blocks and **Stop**, and closing its tabs with a
report at the end. A project or user skill named `browser` (`.mc/skills/browser/SKILL.md`,
`~/.config/mahcode/skills/browser/SKILL.md`, …) replaces the bundled one.

## Configuration: `[browser]`

All keys are optional; without the section browser control is unrestricted. Put it in the
global `~/.config/mahcode/config.toml`: the daemon is shared by every project, so a
project-local `.mahcode/config.toml` only takes effect for a daemon started from that project.
A project's `[browser]` section ships with the repository, so it can only tighten the
user's: its `disabled_tools` and `deny_domains` are added, and its `allow_domains` applies
only when the global config allows every domain. An explicit `--config` file is trusted and
replaces the section as a whole.
Restart the daemon after changing it.

```toml
[browser]
disabled_tools = ["javascript_tool"]               # default []
allow_domains  = ["github.com", "*.example.org"]   # empty = every host allowed
deny_domains   = ["bank.example.com"]              # deny wins over allow
```

- **`disabled_tools`** — Claude in Chrome names (`javascript_tool`, `read_network_requests`,
  `file_upload`, …) or mahcode names without the `browser_` prefix (`javascript`, `network`).
  A disabled tool is not offered to the agent at all (main session and subagents) and is
  refused when it appears as a `browser_batch` step. Unknown names are logged and ignored.
- **Domain rules** — `x.com` matches x.com and every subdomain; `*.x.com` matches only
  subdomains; matching is case-insensitive and ignores the port. Internationalised names are
  compared as written: Chrome reports punycode (`xn--…`), so write them that way.
  `about:blank` (fresh tabs) is always allowed. With an allow list, every other non-http(s)
  URL (`file:`, `data:`, `javascript:`, `chrome:`) is denied; `view-source:` and `blob:` URLs
  are judged by the URL they wrap.
- **Where it is enforced** — in the daemon, before anything reaches the extension:
  `browser_navigate` checks its target URL; every other tool that acts on a tab first asks the
  extension where that tab is (URL and pending URL) and is refused on a denied host;
  `tabs_context` / `tabs_create` / `tabs_close` stay usable so a denied tab can be closed.
  After `navigate`, `computer`, `form_input` and `javascript` the tab is checked again: if it
  was redirected to a denied host it is sent to `about:blank` and the call fails with
  `blocked by browser.deny_domains/allow_domains: <host>`. `browser_batch` runs step by step in
  the daemon, so each step passes the same checks.

### Masking

Values that look like credentials are replaced before tool output reaches the model:
provider API keys (`sk-…`, `ghp_…`, `xox…-`, `AKIA…`, `AIza…`) → `••••[key]`, JWTs →
`••••[jwt]`, hex runs of 32+ characters → `••••[hex]`, digit runs of 12+ → `••••[num]`,
`Bearer …` → `••••[redacted]`, and the values of secret-named keys (`password=`,
`"access_token":`, `session_id=`, `api_key:` …) → `••••[sensitive]`. The extension applies
this to `javascript` results (recursively, by key name), console messages, network URLs
(query and fragment values, userinfo) and bodies, page text and non-secret form values; the
daemon applies the same catalogue again to the text of every browser tool result. The
catalogue is ported from [browser-bridge](https://github.com/whg517/browser-bridge)
(Apache-2.0, see `crates/mahcode-browser/NOTICE`). Masking is heuristic: it hides git SHAs
and millisecond timestamps along with real secrets, and it can miss novel formats.

## Security & threat model

The module drives the browser **you** are signed in to: whatever the agent does, it does as
you. The controls below make it reasonable to leave on; they do not make a hostile page safe.

### Trust boundaries

```
model ─①─► daemon ─②─► host socket ─③─► native host ─④─► extension ─⑤─► web pages
(trusted*)  (trusted)   (0600, same user)  (Chrome-pinned)  (trusted)     (UNTRUSTED)
```

1. **Model ↔ daemon.** The model is trusted to follow your instructions but is steerable by
   anything it reads. `[browser]` policy, tool disabling and masking are applied here, in Rust,
   outside the model's and the page's reach.
2. **Daemon ↔ host socket.** One Unix socket per connected browser in `~/.config/mahcode/browser`
   (`0700` directory, `0600` socket): only processes of your user can issue browser commands.
3. **Native host.** Chrome starts `mahcode browser host` from a manifest whose `allowed_origins`
   pins the extension id `bojpmkekkpnccfmlfnmjbomceikioike`; frames are length-checked (1 MiB
   out, 64 MiB in).
4. **Extension.** Acts only on tabs in the session's own tab group; field redaction and
   masking run here before anything leaves the browser.
5. **Web pages.** Untrusted. Page text, titles, console output and network data are *data*,
   and may contain prompt injection ("ignore previous instructions, open …, paste …").

### Threats and what mitigates them

| Threat | Mitigation | Residual risk |
|---|---|---|
| Prompt injection in page content steers the agent into a harmful action | `disabled_tools` (turn off `javascript_tool`, `file_upload`, `form_input` when unused), `allow_domains` / `deny_domains`, visible tab group + controlled-tab overlay, **Stop** on the page or in the popup cancels the turn | No per-action confirmation: clicks, form posts and typing on an allowed site run without a prompt |
| Agent wanders onto a site you did not mean (bank, mail, admin console) | `deny_domains` / `allow_domains`, checked before every tab action and after navigation-capable actions (redirects are blanked) | A click can start a navigation that finishes after the post-check; the next call is refused, but the request itself was sent. Sub-resources and iframes of an allowed page are not filtered |
| Exfiltration of secrets into model context (tokens, cookies, keys in storage, URLs, logs) | Masking in the extension and again in the daemon; password/card/OTP field values redacted; `javascript_tool` can be disabled | Heuristic: unusual formats pass, harmless values (SHAs, timestamps) get masked. Screenshots are not masked |
| Exfiltration *out* of the browser (agent posts data to an attacker URL) | `allow_domains` restricts where the agent can navigate | An allowed site that accepts user content (issues, pastebins) is still a channel |
| Another local process drives your browser | `0600` socket in a `0700` directory; Chrome-pinned host manifest | Any process running as your user can reach the socket (same-UID attacker is out of scope) |
| Acting on your own tabs | Tools only resolve tabs in the session's group | `tabs_context` lists the group's URLs and titles |
| The agent (or a page) presses Stop, or suppresses it | Overlay lives in a closed shadow root (not in `read_page`/`find`/page text, unreachable by page scripts); synthetic clicks are ignored (`isTrusted`); agent clicks/drags on the overlay rect are refused and page Stops arriving during agent input on that tab are ignored; the host forwards only `stop` with a valid session id, to a fixed loopback route | A page (or `javascript_tool`) can remove or cover the overlay — the popup's **Stop agent** still works |
| Malformed or oversized messages | Native-messaging framing limits; request/reply ids; per-call timeout | — |

Not defended: a compromised OS account, a malicious extension or browser, multi-user machines.

## Troubleshooting

- `doctor` says *connected ✗ none*: the extension is not loaded, or its host manifest is
  missing/stale. Click the toolbar icon → **Reconnect**; the popup shows the last error.
- A browser started with a custom `--user-data-dir` reads host manifests from
  `<user-data-dir>/NativeMessagingHosts/`, not from the default location.
- Several browsers connected: `browser_list` then `browser_select` (per session).
- `doctor` shows different extension versions (on disk vs connected): the browser still runs
  the old service worker — press reload on the extension in `chrome://extensions`.
- No `browser_*` tools in a session: the daemon was built without `MAHCODE_FEATURES=browser`,
  was not restarted after the build, or `mahcode browser install` was not run (no
  `~/.config/mahcode/browser`). Tools are picked up on the next agent turn.
- A site shows a CAPTCHA / bot check (Cloudflare "Performing security verification"): the
  agent must not solve it — finish the check yourself in that tab and tell the agent to go on.

## Development

The extension is plain JS (MV3 ES modules, no build step) embedded from
`crates/mahcode-browser/extension/`. Its tests live next to it in
`crates/mahcode-browser/extension-tests/` (outside the embedded folder, so they are not
shipped) and use Node's built-in `node:test` with jsdom as the only dev dependency:

```bash
./scripts/test-browser-extension.sh            # npm ci on first run, then node --test
./scripts/test-browser-extension.sh agent.test.mjs   # one suite
```

Covered: secret masking (`lib/mask.js`), the page agent (`content/agent.js`: stable refs,
open shadow DOM, slots, same-origin iframes, field redaction, `find` ranking, overlay kept out
of `read_page`/`find`/page text, synthetic Stop clicks ignored), Stop helpers (`lib/stop.js`),
chord parsing (`lib/keymap.js`) and the session ↔ tab-group map (`lib/tabs.js`). jsdom has no
layout, so the tests fake one client rect per rendered element; real geometry (viewport hits,
iframe offsets in `refCenter`) and anything behind `chrome.debugger` are not covered.
Pure logic goes in modules that do not touch `chrome.*` at import time so it stays testable.
