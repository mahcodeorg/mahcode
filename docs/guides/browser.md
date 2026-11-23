# Browser control (optional module)

Lets mahcode agents drive your real Chromium browser — your tabs, your sign-ins — with
the same tool surface as Claude in Chrome. It is an **optional module**: the code lives
in `crates/mahcode-browser` and is compiled in only with the `browser` cargo feature.

```
agent ─► daemon (browser_* tools) ─► ~/.config/mahcode/browser/<pid>.sock
      ─► `mahcode browser host` (native messaging) ─► mahcode extension ─► CDP ─► tabs
```

## Install

1. Build with the module:

   ```sh
   MAHCODE_FEATURES=browser ./scripts/daemon.sh deploy   # or put MAHCODE_FEATURES=browser in local.env
   # plain cargo: cargo install --path crates/mahcode-cli --features browser
   ```

2. Register the native host and unpack the extension:

   ```sh
   mahcode browser install
   ```

   This writes `dev.mahcode.browser.json` into `NativeMessagingHosts/` of every installed
   Chromium-family browser (Chrome, Chromium, Brave, Edge, Arc, Vivaldi, Opera), unpacks the
   extension to `~/.config/mahcode/browser-extension`, and creates
   `~/.config/mahcode/browser`, which switches the browser tools on for new agent turns.

3. In the browser open `chrome://extensions`, enable **Developer mode**, click **Load
   unpacked** and pick `~/.config/mahcode/browser-extension`. The extension id must be
   `bojpmkekkpnccfmlfnmjbomceikioike` (fixed by the `key` in its manifest).

4. Check every link:

   ```sh
   mahcode browser doctor
   ```

After upgrading mahcode, rerun `mahcode browser install` and press the reload button of the
extension in `chrome://extensions` (Chrome keeps the old service worker otherwise).

`mahcode browser uninstall` removes the host registrations, the unpacked extension and the
socket directory; remove the extension itself in `chrome://extensions`.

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

- Each mahcode session gets its own purple tab group (`mahcode <session>`); tools act only on
  tabs in that group. `navigate` and `tabs_create` create the group when missing.
- Screenshots are JPEG in CSS pixels (long edge ≤ 1568); click coordinates use the same
  pixels. They reach the model as image attachments (`ToolResult.images`); only the newest
  three image-bearing results are resent in later requests.
- A "mahcode is controlling this tab" badge marks controlled pages; Chrome also shows its
  "started debugging this browser" bar while CDP is attached.
- Password / card / token field values are shown as `[redacted]` in `read_page` and `find`.
- No domain blocklist. Browser pages (`chrome://`, the Web Store) cannot be automated.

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

## Troubleshooting

- `doctor` says *connected ✗ none*: the extension is not loaded, or its host manifest is
  missing/stale. Click the toolbar icon → **Reconnect**; the popup shows the last error.
- A browser started with a custom `--user-data-dir` reads host manifests from
  `<user-data-dir>/NativeMessagingHosts/`, not from the default location.
- Several browsers connected: `browser_list` then `browser_select` (per session).
