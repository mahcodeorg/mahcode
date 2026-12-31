# mahcode native app (experiment)

A first version of a native Linux app built with [Rune](https://github.com/anomalyco/rune), to
judge how it looks and feels next to the web UI. It shows the bots list, each bot's chat and the
bot overview beside it. In a chat there are live replies over `/api/ws`, sending, Stop and a
composer; questions and permission requests are shown, and answered in the web app. From the
overview a person can stop, delete, compact and check the mailbox. A session a bot manages is
read only.

```sh
cd rune-app
cargo run --release                        # the daemon at http://127.0.0.1:4040
cargo run --release -- --url http://host:4040     # or MAHCODE_URL=…
cargo run --release -- --fixtures <dir>    # saved responses, no daemon
cargo run --release -- --bot "Name"        # open one chat at start
```

Building requires rustc ≥ 1.99. If git rewrites `https://github.com/` to ssh (`url.<...>.insteadOf`),
cargo's built-in git cannot use the ssh agent; fetch the Rune dependency with
`CARGO_NET_GIT_FETCH_WITH_CLI=true cargo build`.

A fixtures folder holds `bots.json` (`GET /api/bots`) and `m_<session id>.json`
(`GET /api/sessions/{id}/messages`), optionally with `m_<session id>.more` containing `true`.
`access_<bot id>.json` (`GET /api/bots/{id}/access`) is optional and only read for personal bots.
Also optional: `ui-state.json` (bot order), `models.json` (model names) and `git_<session id>.json`
(branch), and `bot-permissions.json` (`GET /api/bot-permissions`, the Fork dialog's switches). With
fixtures there is no live connection, so nothing can be sent.

A window that talks to a daemon keeps drafts and unconfirmed messages in
`~/.local/state/mahcode-app/<host>.json`, and marks the open chat read while it has the focus. A
run without a window does neither.

The overview reads `sessions.json`, `models.json`, `utility.json`, `telegram.json`,
`automations_<bot id>.json`, `context_<bot id>.json`, `mailbox_<bot id>.json`,
`blocked_<bot id>.json`, `mcp_<session id>.json` and `quota_<provider>.json`, each the body of the
matching `GET`. The projects sidebar additionally reads `projects.json`,
`workspaces_<project id>.json`, `sessions.json` and `ui-state.json`. A missing file reads as empty;
`<name>.error` holds the message of a failed read.
Actions are refused on saved responses.

The model picker reads `models.json`, `favorites.json` (`GET /api/models/favorites`) and
`engines.json` (`GET /api/models/engines`).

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

## The model picker

The model button under the message box opens it: search across every provider, favorites,
providers with their models, older versions folded away, and the effort of the model in use. A
phone-width window gets a sheet from the bottom. Keys: up and down move, left and right change
provider, Shift with left or right sets the effort, Enter chooses, Escape clears the search and
then closes.

A choice is saved to the bot at once, and a star to the daemon's favorites. Before the first
message on a new model the app asks the daemon whether the history has to be handed over; if so,
a card above the message box offers a summary or the chat as it is, and the message waits. A
session a bot manages cannot change the model.

## Layout of the code

- `src/model/` — types, the HTTP client, paging, the card parsers (`cards.rs`, `mail.rs`) and row
  building with turn folding (`rows.rs`). The live connection is `socket.rs` (its own thread) and
  `wire.rs`; `outbox.rs` holds messages the daemon has not confirmed and `store.rs` writes them to
  disk. No UI code.
- `src/loader.rs` — runs the reads off the UI thread.
- `src/ui/state.rs` — the app state; `live.rs` applies what the daemon pushes and `send.rs` sends,
  retries and stops. All of it is keyed by session id. `models.rs` is the chat's side of the model
  picker.
- `src/model/picker.rs` — what the picker lists, searches and does with a key. It knows nothing of
  chats.
- `src/ui/kit/picker.rs` — the picker itself. A screen gives it a `Host` (its state, the data, what
  to do with a choice or a star) and a `Frame` (what to hang from, how wide), so a bot's
  preferences can use it for the utility model.
- `src/model/overview/` — what the overview reads and does. `store.rs` holds it, and
  `Store::apply` is the one way fresh data gets in. Live events ask for the sessions early;
  the open panel also polls (`ui/overview/actions.rs`).
- `src/model/sidebar/` — types, read-only GET requests, store (`Store::apply`), the worker that
  reads them and pure grouping/status/model/time logic with unit tests. The worker reads what a
  live event names, at most three requests at a time, with one poll a minute as a fallback. The
  session list is one, in the overview's store.
- `src/ui/sidebar/` — personal bots section and rounded project cards with bots, sessions and
  worktrees underneath, smooth animated folding and read-only fixture/offline states. A session
  opens in the chat view with or without a bot selected; nothing is sent to it. Bot rows also
  support a context menu (`menu.rs`: right-click, hover/focus `...` button, touch long press,
  Menu / Shift+F10) with Preferences, Copy bot name (toast), Fork bot (`fork/`, `POST /api/bots/{id}/fork`),
  and Move up / Move down; dragging (`drag.rs`: mouse threshold or touch long-press drag, with a
  marked landing place and auto-scroll) reorders bots within Personal or the same project, saving `bot_order` only via `PUT /api/ui-state` with
  revision-conflict replay and live `ui_state_changed` sync.
- `src/model/compaction.rs` — live compaction state, real summary progress stage tracking,
  UTF-8 size capping (`64 KiB` thinking / `128 KiB` output), and non-regressing snapshot/WS event
  merging matching the web app.
- `src/model/context.rs` — Bot Context types, text helpers, HTTP client calls
  (`/api/bots/{id}/context*` and `/api/sessions/{id}/compaction/live`), and stamped background
  worker protocol so late replies for another bot or closed dialog are dropped.
- `src/ui/overview/` — the panel, its dialogs, the view of a managed session, the animated
  compaction card (`compaction.rs`, `compaction_state.rs`) with the Live compaction modal (Live
  and Reading tabs, streaming thinking/output, auto-scroll, copy, retry/queued/failed/completed
  states), and Bot Context (`context_view.rs`, `context_items.rs`, `context_history.rs`,
  `context_state.rs`) with the animated update card, sectioned items, inline editor with discard
  guard, delete confirmation, rendered view, and paged history with undo. The bot's chat stays
  laid out under the managed session view; hiding it moved its scroll place.
- `src/model/settings/` — bot preferences draft, dirty tracking, validation, minimal PATCH body,
  schedule builder (a port of the web's, with time zones in `zoned.rs`), and the background HTTP
  worker: each request has its own thread, so a slow one does not hold up the rest.
- `src/ui/preferences/` — the bot preferences dialog (General, Avatar, Utility model, Schedules,
  Permissions, Agent mailbox, Telegram), opened from the overview header's gear button or via
  `State::open_preferences(bot_id, page)`.
- `src/ui/kit/` — reusable components: plain data and callbacks in, no knowledge of chats or app
  state. Colours, spacing, radii and type sizes live in `kit/theme.rs`, which carries the colours of
  `frontend/src/index.css`. General motion primitives live in `kit/motion/` (shared timing/easing
  constants and Reduce Motion helper; no domain concepts).

### Motion building blocks (`src/ui/kit/motion/`)

| Effect | What it is for | Options |
| --- | --- | --- |
| `condense` | Lines folding into one block across 5 stages (`waiting`, `reading`, `thinking`, `writing`, `finishing`) | `key`, `stage`, `size` (48×48 scaled uniformly), `reduced_motion` |
| `snake_border` | Light travelling clockwise around a card or full dialog; calm hairline keeps exact outer size | `key`, `radius`, `width`, `color`, `seconds`, `glow_blur`, `glow_spread`, `glow_alpha`, `active`, `danger`, `reduced_motion` (`.wide()` preset) |
| `snake_ring` | Circular conic light ring (shares `conic_frame` with `snake_border`) | `key`, `width`, `color`, `variant` (`Active` 2.2 s, `Calm` 4.2 s 6-stop seamless, `Static`), `reduced_motion` |
| `sweep` | Soft horizontal band of light passing across a bar or card | `Sweep::bar()` (2.4 s, 0.55 still), `row()` (3.0 s, 12%), `row_fast()` (1.8 s, 18%), `color` |
| `shimmer` | Glyph-only highlight sweeping right-to-left over 2.2 s linear (counter-sliding masked pair) | `key`, `font`, `color`, `highlight`, `active`, `reduced_motion` |
| `slide_in` | Height 0→natural and opacity 0→1 in 300 ms ease-out for any child | `key`, `visible`, `reduced_motion`, `child` |
| `stage_in` | Opacity 0→1 and +4 px→0 in 300 ms ease-out whenever `key` changes | `key`, `words`, `font_size`, `color`, `reduced_motion` |
| `spinner_ring` | 12-step ring spinner (1 s) | `dim`, `color`, `reduced_motion` |
- `src/ui/transcript/` — maps transcript rows onto the kit. Which card a message gets follows
  `frontend/src/components/session/Transcript.tsx`.
- `src/ui/gallery.rs`, `gallery/` — the `--gallery` page.

Avatars are bundled from `rune-app/assets/avatars/`.

`frontend/...` paths in this folder name the removed web app; read them at tag `v1.12.0`.

`Cargo.toml` names `rune-runtime` although the app does not use it: at the pinned revision
`rune-host` does not compile on Linux without that crate's `test-helpers` feature.
