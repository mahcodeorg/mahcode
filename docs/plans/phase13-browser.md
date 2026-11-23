# Phase 13 — Browser control (Claude-in-Chrome parity)

Status: Units 1–4 delivered (2026-11-23); user guide `docs/guides/browser.md`. Goal: let a mahcode agent drive the user's **real Chromium
browser** (their tabs, their sign-ins) with the same tool surface as Claude in Chrome, so
prompts and skills written for Claude in Chrome work unchanged.

## 1. Research summary

| Project | Shape | Takeaway |
|---|---|---|
| **Claude in Chrome** (Anthropic) | MV3 extension + native messaging host (`com.anthropic.claude_code_browser_extension` → `~/.claude/chrome/chrome-native-host`, i.e. `claude --chrome-native-host`) + MCP tools inside Claude Code | **Closed source.** Only the tool contract is public (21 tools). Has a domain blocklist. |
| [noemica-io/open-claude-in-chrome](https://github.com/noemica-io/open-claude-in-chrome) | Clean-room clone: MCP server ↔ TCP ↔ native host ↔ MV3 extension | Proves parity is reachable (same turns/latency on the REAL benchmark), 0.12 s per action vs 0.31 s. |
| [darrinm/browser-driver-mcp](https://github.com/darrinm/browser-driver-mcp) (MIT) | `MCP stdio → Unix socket → native host → native messaging → extension → CDP (chrome.debugger)` | Cleanest reference: same tool names/params, MCP tab group, refs into shadow DOM / cross-origin iframes, sensitive-value redaction, agent cursor + Stop. |
| [browser-use/plugins](https://github.com/browser-use/plugins) | Plugin = `.mcp.json` (`uvx browser-use --cli-mcp`, tools `browser_exec` + `browser_screenshot`) + `SKILL.md` | A "plugin" is just MCP registration + skill; real Chrome via CDP or cloud browser. |
| [browserless/claude-plugin](https://github.com/browserless/claude-plugin) | Hosted MCP + 9 skills (scrape, crawl, map, lighthouse…) | Cloud headless only — not the user's browser. Useful idea: task skills on top of one MCP. |
| opencode-chromium 1.8.1 (already installed for OpenCode, `~/.config/opencode/browser`) | 4 coarse tools (`browser_run/observe/session/finalize`) + action memory | Mahcode already discovers it via OpenCode MCP config, but **screenshots are lost** (see §2). |

## 2. Blocking gap in mahcode today

`mahcode_core::ToolResult { call_id, output: String, is_error }` is text-only, and the MCP
client drops `image` content. A browser agent without screenshots is half-blind. This gap
also cripples every existing image-returning MCP server, so it is fixed first.

## 3. Architecture

```
agent tool call ─► mahcode daemon (BrowserBridge) ─► Unix socket ~/.config/mahcode/browser/<browser>-<pid>.sock
                                                            ▲
                         `mahcode browser host`  (native messaging host, stdio 4-byte LE framing)
                                                            ▲  chrome.runtime.connectNative("dev.mahcode.browser")
                         MV3 extension `browser-extension/` ─► chrome.debugger (CDP) + chrome.scripting ─► tabs in the "mahcode" tab group
```

- **Native host is the mahcode binary itself** (`mahcode browser host`, like `claude --chrome-native-host`): no Node runtime needed.
- **Optional module** (user decision 2026-11-23): everything lives in `crates/mahcode-browser`
  (Rust + `extension/`), compiled in only with the `browser` cargo feature of
  `mahcode-server` / `mahcode-cli` (`MAHCODE_FEATURES=browser ./scripts/daemon.sh build`).
- **Tools are native Rust tools** registered by the daemon (not an external MCP), so they work for every session, subagent, the TUI, web UI and the iOS app (the daemon on the Mac drives the Mac's Chrome).
- **Extension** is plain JS, no build step, fixed `key` in `manifest.json` → stable extension ID for `allowed_origins`. Loaded unpacked from the repo (store publishing later, optional).
- Multiple browsers (Chrome, Brave, Arc, Edge…) may connect; `list_connected_browsers` / `select_browser` pick one.

### Tool surface (Claude-in-Chrome params, `browser_` prefixed names)

Agent names are `browser_<name>` (e.g. `browser_navigate`) so `find`/`computer` are not
mistaken for workspace tools; the extension protocol uses the Claude-in-Chrome names:
`tabs_context_mcp`, `tabs_create_mcp`, `tabs_close_mcp`, `navigate`, `computer`
(click variants, type, key, scroll, scroll_to, hover, drag, wait, screenshot, zoom),
`read_page` (a11y outline with `ref_N`), `find`, `form_input`, `get_page_text`,
`javascript_tool`, `read_console_messages`, `read_network_requests`, `resize_window`,
`file_upload`, `browser_batch`, `list_connected_browsers`, `select_browser`.
Deferred: `gif_creator`, `upload_image`, `shortcuts_*`.

### Safety

- Tools act only on tabs in the agent's tab group; user tabs are never touched unless explicitly claimed.
- On-page agent cursor + **Stop** button in the overlay cancels the running turn.
- Password/credit-card field values are redacted in `read_page`/`form_input` echoes.
- Optional `[browser]` config: `enabled`, `allow_domains`, `deny_domains` (no built-in blocklist), `javascript_tool` on/off.
- Socket is `0600` in a `0700` dir; host only answers our extension ID.

## 4. Units

| Unit | Area | Deliverable |
|---|---|---|
| 13.1 | core + provider + server | `ToolResult.images: Vec<ImageAttachment>` (`serde(default)`); Anthropic `tool_result` image blocks, OpenAI/ChatGPT/Gemini equivalents; MCP client passes `image` content through; history pruning keeps the last N screenshots. |
| 13.2 | cli | `mahcode browser host` (native messaging framing ↔ Unix socket), `mahcode browser install` (manifests for Chrome/Chromium/Brave/Edge/Arc/Vivaldi on macOS + Linux), `mahcode browser doctor`. |
| 13.3 | `browser-extension/` | MV3 service worker: connectNative, tab group, CDP input + screenshots, tabs/navigate/computer. |
| 13.4 | `browser-extension/` | `read_page` / `find` / `form_input` / `get_page_text` (refs, shadow DOM, iframes, redaction), console + network buffers, overlay cursor + Stop. |
| 13.5 | tools/server | `BrowserBridge` in the daemon + Rust tool definitions, `browser_batch`, config gate, TUI/web tool cards. |
| 13.6 | agent | Bundled `browser` skill (when/how to use, safety rules), docs `docs/guides/browser.md`, STATE.md. |

Each unit follows AGENTS.md §4 (gates, separate `*_tests.rs`, <1000 lines/file, commit, push, install).

### Gap-closing units (review 2026-11-23)

Delivered Units 1–5 diverged from the agreed design: whg517/browser-bridge was not used, there is no
vision gate, no skill, no Stop, no config gate and no JS tests. Decision (user, 2026-11-23): keep the
own extension (Claude-in-Chrome surface, CDP input; browser-bridge would need that layer rewritten
anyway and its MCP server duplicates mahcode's tool system) and port browser-bridge's strengths
(masking patterns, per-tool disable, threat model; Apache-2.0, attributed).

| Unit | Area | Deliverable |
|---|---|---|
| 13.6 | provider + agent | Per-model `vision` capability (family defaults + config override). Non-vision models get a text note instead of images, pointing to `browser_read_page`. |
| 13.7 | browser + server | `[browser]` config: `javascript_tool` on/off, `allow_domains` / `deny_domains` enforced in the daemon before relay; browser-bridge masking (JWT, long hex/digit runs, API keys, sensitive names); threat model in `docs/guides/browser.md`. |
| 13.8 | extension + browser + server | In-page Stop control: overlay → native host → daemon → cancels the session turn. |
| 13.9 | extension | `node:test` suites for `content/agent.js` (refs, shadow DOM, redaction) and `lib/keys.js`; no build step. |
| 13.10 | agent | Bundled `browser` skill (when to use, snapshot-first for non-vision models, safety rules). |
| 13.11 | tui | Screenshot preview in browser tool cards. |
| 13.12 | browser + docs | `save_to` on `browser_computer` screenshot/zoom (write the image to a workspace file through the `write` path guard) + step-by-step install guide. Generic `mahcode module …` / global `mcp.json` deferred until a second module exists (decided 2026-11-23). |

## 5. Out of scope (v1)

Cloud daemon (k3s) driving a local browser through the relay; headless/cloud browsers
(browser-use cloud, browserless); action memory/recipes; Chrome Web Store publishing.
