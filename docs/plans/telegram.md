# Telegram integration

One Telegram bot, created by the user in @BotFather, stands in front of all
mahcode Project Bots. For now only the owner uses it; other people with
restricted bots may come later, so links are keyed by Telegram user id. The
daemon needs no public address: it long-polls `getUpdates`.

## Step 1 (built): settings, connection, linking

### Code

- `crates/mahcode-server/src/telegram/`: `api.rs` (Bot API over `reqwest`),
  `store.rs` (files), `poll.rs` (long-poll loop, incoming messages), `mod.rs`
  (handle and lifecycle), `routes.rs`; tests use the local server in `fake.rs`.
- The handle reaches routes as an `Extension` layered in `daemon.rs`.
- UI: Settings → Integrations → Telegram
  (`frontend/src/components/settings/sections/TelegramSection.tsx`).

### Storage

`<data_dir>/telegram/` (0700): `token` and `state.json` (0600). `state.json`
holds the bot, the on/off switch, linked accounts by user id and the update
offset. Nothing goes into the database or the synced UI state.

### Behaviour

- Connect validates the token with `getMe` and starts one poll loop. Settings
  changes start and stop it; no daemon restart is needed.
- The linking code is 128 random bits, kept in memory only, single use, valid
  for 10 minutes. A daemon restart drops it; the page offers a new one.
- The offset is saved before an update is handled, so a restart never repeats
  one (a crash mid-handling loses that one update).
- Only private chats. An unlinked sender gets no reply, except one rate-limited
  answer to a wrong or expired `/start <code>`.
- A linked account gets a short help for `/start` and `/help`, and "coming
  next" for other text. Nothing from Telegram reaches a session.
- 401 stops polling until the token is replaced. 409 is explained (another
  poller, or a webhook, which is never deleted) and retried. 429 waits for
  `retry_after`. Network errors back off from 1 s to 60 s. 403 is shown as
  "blocked" and keeps the link.
- Disconnect removes the token and the links.

### Routes (`/api/v1/telegram/`)

`status`, `connect`, `disconnect`, `link-code`, `links/{user_id}` (DELETE),
`test`, `enabled`. Authentication is that of the relay routes: the bearer token
whenever one is configured; a daemon without one serves them to loopback only
(loopback peer and `Host`, same origin). No response contains the token.

Relay clients follow the relay-route precedent: they may read status (without
the linking code), send a test message, unlink and switch the bot off. They get
`403 relay_forbidden` for connect, disconnect, link-code and switching on.

### Security notes

- The token is part of every Bot API URL: errors drop the URL and are
  scrubbed, redirects and referers are off.
- There is no Telegram MCP tool, for external or native sessions.
- As with other secret files (`docs/security.md`, "No sandbox for tools"),
  agent tools running as the daemon user can read the token file.
- `MAHCODE_TELEGRAM_API_URL` points a daemon at a local fake server; only
  loopback hosts are accepted.

## Step 2 (outline): talking to bots

- Bots send with a `send_telegram` tool. The daemon prefixes the bot's emoji
  and bold name.
- Store `(chat_id, message_id) -> bot` (`send_message` already returns the id).
  A swipe-reply goes to the bot that sent that message.
- Plain text goes to the last bot that wrote, or the daemon asks with buttons
  when several bots wrote since the user's last message (needs
  `callback_query` in `allowed_updates`).
- Answers to Telegram messages go back to Telegram.
- Decide what happens to messages that queued while the daemon was off, and
  whether delivery must survive a crash (step 1 is at-most-once).
