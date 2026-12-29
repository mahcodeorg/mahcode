# mahcode native app (experiment)

A first version of a native Linux app built with [Rune](https://github.com/anomalyco/rune), to
judge how it looks and feels next to the web UI. It shows the bots list, each bot's chat and the
bot overview beside it. From the overview a person can stop, delete, compact and check the mailbox;
nothing else is written.

```sh
cd rune-app
cargo run --release                        # the daemon at http://127.0.0.1:4040
cargo run --release -- --url http://host:4040     # or MAHCODE_URL=…
cargo run --release -- --fixtures <dir>    # saved responses, no daemon
cargo run --release -- --bot "Name"        # open one chat at start
```

A fixtures folder holds `bots.json` (`GET /api/bots`) and `m_<session id>.json`
(`GET /api/sessions/{id}/messages`), optionally with `m_<session id>.more` containing `true`.
`access_<bot id>.json` (`GET /api/bots/{id}/access`) is optional and only read for personal bots.
The overview reads `sessions.json`, `models.json`, `utility.json`, `telegram.json`,
`automations_<bot id>.json`, `context_<bot id>.json`, `mailbox_<bot id>.json`,
`blocked_<bot id>.json`, `mcp_<session id>.json` and `quota_<provider>.json`, each the body of the
matching `GET`. The projects sidebar additionally reads `projects.json`,
`workspaces_<project id>.json`, `sessions.json` and `ui_state.json`. A missing file reads as empty;
`<name>.error` holds the message of a failed read.
Actions are refused on saved responses.

Keep real chats out of the repository.

`demo/` is made-up data with every card (`--bot Cards`) and every Markdown element
(`--bot Markdown`):

```sh
cargo run -- --fixtures demo --bot Cards
cargo run -- --gallery              # each component of ui/kit in its states
```

Without a window (Rune's headless renderer, debug builds):

```sh
cargo run -- --fixtures <dir> --bot "Name" --snap shot.png --settle --size 1200x800 --theme dark
```

## Layout of the code

- `src/model/` — types, the HTTP client, paging, the card parsers (`cards.rs`, `mail.rs`) and row
  building with turn folding (`rows.rs`). No UI code.
- `src/loader.rs` — runs the reads off the UI thread.
- `src/model/overview/` — what the overview reads and does. `store.rs` holds it, and
  `Store::apply` is the one way fresh data gets in. There are no live events yet: the open panel
  polls (`ui/overview/actions.rs`).
- `src/model/sidebar/` — types, read-only GET requests, store (`Store::apply`), background polling
  worker and pure grouping/status/model/time logic with unit tests.
- `src/ui/sidebar/` — personal bots section and rounded project cards with bots, sessions and
  worktrees underneath, smooth animated folding and read-only fixture/offline states.
- `src/ui/overview/` — the panel, its dialogs and the view of a managed session. The bot's chat
  stays laid out under that view; hiding it moved its scroll place.
- `src/ui/kit/` — reusable components: plain data and callbacks in, no knowledge of chats or app
  state. Colours, spacing, radii and type sizes live in `kit/theme.rs`, which carries the colours of
  `frontend/src/index.css`.
- `src/ui/transcript/` — maps transcript rows onto the kit. Which card a message gets follows
  `frontend/src/components/session/Transcript.tsx`.
- `src/ui/gallery.rs`, `gallery/` — the `--gallery` page.

Avatars are bundled from `frontend/src/assets/`.

`Cargo.toml` names `rune-runtime` although the app does not use it: at the pinned revision
`rune-host` does not compile on Linux without that crate's `test-helpers` feature.
