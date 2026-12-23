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
offset. None of these go into the database or the synced UI state.

### Behaviour

- Connect validates the token with `getMe` and starts one poll loop. Settings
  changes start and stop it; no daemon restart is needed.
- The linking code is 128 random bits, kept in memory only, single use, valid
  for 10 minutes. A daemon restart drops it; the page offers a new one.
- Only private chats. An unlinked sender gets no reply, except one rate-limited
  answer to a wrong or expired `/start <code>`.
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
- As with other secret files (`docs/security.md`, "No sandbox for tools"),
  agent tools running as the daemon user can read the token file.
- `MAHCODE_TELEGRAM_API_URL` points a daemon at a local fake server; only
  loopback hosts are accepted.

## Step 2 (built): chatting with Project Bots

### Behaviour

- Per bot (Bot settings → Telegram), both off by default: **Telegram** (listed,
  may send and receive) and **Also message me about important events** (charter
  wording only). Optional emoji; the default follows the avatar.
- Every bot message is headed `emoji **name**` by the daemon, on every part of a
  split message. The limit is counted in UTF-16 units, which is never below
  Telegram's count. An answer is cut after 10 parts with a notice. Help and the
  bot list are the daemon's own messages and have no header.
- Markdown becomes Telegram HTML (bold, italic, strike, code, code blocks,
  http/https/tg/mailto links; tables become ` | ` rows). If Telegram cannot
  parse it, the part is sent as plain text. 429 waits for `retry_after`.
- Routing: a swipe reply goes to the sender of that message and quotes up to 200
  characters of it, marked as data. Otherwise: the only bot that wrote since the
  user's last message; several → "Who is this for?" with a button each (10
  minutes, single use); none → the bot last talked to; never → the bot list.
  "Since" compares Telegram message ids, so send timing cannot reorder it.
  Automatic answers count as the bot writing.
- `/bots` picks the current bot, `/help` explains; both are registered with
  `setMyCommands`.
- A message enters the session like one from the app: it steers a running turn,
  else starts or queues one (behind compaction too). The transcript marks it
  `messages.via = 'telegram'` and the app shows "via Telegram". While a
  structured question is pending, or the session is being combined, it is
  refused with a reason.
- The final assistant text of that turn is sent back, with "typing" shown
  meanwhile. Tool steps, thinking and turns without a Telegram message are not
  sent. A failed or stopped turn sends one short line. A question or permission
  prompt sends "open mahcode" once; answering from Telegram is step 3.
- `send_telegram` (`text`, plus `bot_id` / `session_id` when the caller is
  unknown) is in the shared MCP catalog. A known caller sends only as its own
  bot; workers are refused. 10 messages a minute and 60 an hour per bot
  (tool only; answers are not limited).
- Charter line, only while connected, linked and on for the bot.

### Delivery and crashes

`telegram/chat.json` (0600) holds who sent each message (last 5000, 90 days),
recent update ids and the accepted, unanswered messages. A message is stored
there, with the id it will have in the transcript, **before** the update offset
moves. So:

- a crash before the offset is saved repeats the update, which is recognised;
- a crash before delivery delivers it at the next start;
- the transcript accepts an id once, so a command never runs twice.

An answer is forgotten just before it is sent: a crash there loses that answer
(it is in mahcode) rather than sending it twice. Messages sent while the daemon
was off are handled when it starts (Telegram keeps them for 24 hours).

### Security notes

- Only a linked account in its private chat, for messages and button presses.
- Telegram text has the rights of text typed in the app; the session's
  permission mode applies.
- Message text and the token are not logged. `chat.json` holds message text only
  until it is answered.
- The bot switches are set over the HTTP API (not the `bot_update` MCP tool).
  As in step 1, a tool running as the daemon user can reach that API and the
  token file.
- An MCP client that sends no session header can name any bot whose switch is
  on.

### Code

`telegram/`: `inbound.rs` (routing), `deliver.rs`, `answers.rs` (watcher),
`outbound.rs`, `format.rs`, `tool.rs`, `chat_store.rs`, `bot_settings.rs`
(table `bot_telegram`). Tests: `tests_chat.rs`, `tests_chat_tools.rs`,
`format_tests.rs`.

Not yet: photos, files, voice, approval buttons, several people.
