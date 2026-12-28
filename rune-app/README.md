# mahcode native app (experiment)

A first version of a native Linux app built with [Rune](https://github.com/anomalyco/rune), to
judge how it looks and feels next to the web UI. It reads only: the bots list and each bot's chat.

```sh
cd rune-app
cargo run --release                        # the daemon at http://127.0.0.1:4040
cargo run --release -- --url http://host:4040     # or MAHCODE_URL=…
cargo run --release -- --fixtures <dir>    # saved responses, no daemon
cargo run --release -- --bot "Name"        # open one chat at start
```

A fixtures folder holds `bots.json` (`GET /api/bots`) and `m_<session id>.json`
(`GET /api/sessions/{id}/messages`), optionally with `m_<session id>.more` containing `true`.
Keep real chats out of the repository.

Without a window (Rune's headless renderer, debug builds):

```sh
cargo run -- --fixtures <dir> --bot "Name" --snap shot.png --settle --size 1200x800 --theme dark
```

## Layout of the code

- `src/model/` — types, the HTTP client, paging and row building. No UI code.
- `src/loader.rs` — runs the reads off the UI thread.
- `src/ui/` — the view. `theme.rs` carries the colours of `frontend/src/index.css`.

Avatars are bundled from `frontend/src/assets/`.

`Cargo.toml` names `rune-runtime` although the app does not use it: at the pinned revision
`rune-host` does not compile on Linux without that crate's `test-helpers` feature.
