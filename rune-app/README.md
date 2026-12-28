# mahcode native app (experiment)

A first version of a native Linux app built with [Rune](https://github.com/anomalyco/rune), to
judge how it looks and feels next to the web UI. It has the bots list and each bot's chat: sending, live replies over `/api/ws`, Stop, and a
composer. Questions and permission requests are shown, and answered in the web app.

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
Also optional: `ui-state.json` (bot order), `models.json` (model names) and `git_<session id>.json`
(branch). With fixtures there is no live connection, so nothing can be sent.

A window that talks to a daemon keeps drafts and unconfirmed messages in
`~/.local/state/mahcode-app/<host>.json`, and marks the open chat read while it has the focus. A
run without a window does neither.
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
  building with turn folding (`rows.rs`). The live connection is `socket.rs` (its own thread) and
  `wire.rs`; `outbox.rs` holds messages the daemon has not confirmed and `store.rs` writes them to
  disk. No UI code.
- `src/loader.rs` — runs the reads off the UI thread.
- `src/ui/state.rs` — the app state; `live.rs` applies what the daemon pushes and `send.rs` sends,
  retries and stops. All of it is keyed by session id.
- `src/ui/kit/` — reusable components: plain data and callbacks in, no knowledge of chats or app
  state. Colours, spacing, radii and type sizes live in `kit/theme.rs`, which carries the colours of
  `frontend/src/index.css`.
- `src/ui/transcript/` — maps transcript rows onto the kit. Which card a message gets follows
  `frontend/src/components/session/Transcript.tsx`.
- `src/ui/gallery.rs` — the `--gallery` page.

Avatars are bundled from `frontend/src/assets/`.

`Cargo.toml` names `rune-runtime` although the app does not use it: at the pinned revision
`rune-host` does not compile on Linux without that crate's `test-helpers` feature.
