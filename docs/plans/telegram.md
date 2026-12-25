# Telegram integration

Up to two Telegram bots, created by the user in @BotFather. The **system bot**
stands in front of all mahcode Project Bots and is used by the owner. The
**personal bot** is shared by all personal bots, each with one invited person
(see the last section). Links are keyed by Telegram user id. The daemon needs
no public address: it long-polls `getUpdates`. Steps 1–3 below describe the
system bot; the personal one works the same except where said.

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
  `messages.via = 'telegram'` and the app shows "via Telegram". While the
  session is being combined, or a question is pending that the message does not
  answer, it is refused with a reason.
- The final assistant text of that turn is sent back, with "typing" shown
  meanwhile. Tool steps, thinking and turns without a Telegram message are not
  sent. A failed or stopped turn sends one short line.
- `send_telegram` (`text`, plus `bot_id` / `session_id` when the caller is
  unknown) is in the shared MCP catalog. A known caller sends only as its own
  bot; workers are refused. 10 messages a minute and 60 an hour per bot
  (tool only; answers are not limited).
- Charter line, only while connected, linked and on for the bot. Antigravity and
  Codex get the charter once per conversation, so a change of the line (or
  Telegram going off) is passed on with the next message.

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

## Step 3 (built): questions, approvals, files, stop

### Questions and permission requests

- Sent for the bot's own session and, for permissions, its direct subagents
  (named): what the app shows on the bot. Requests of worker sessions the bot
  created are not sent, because the app does not show them on the bot.
- Sent when the turn came from Telegram; otherwise only with "Also message me
  about important events". Each request is sent once per chat.
- Questions: a button per option; multiple choice toggles, then **Done**. A
  reply to the message answers with typed text, and so does just typing when
  that bot is the one the message goes to. More than 12 options have no
  buttons. The only answerable questions are those of the `question` tool; the
  CLI engines' own question tools are not answerable in the app either.
- Permissions: **Allow once** and **Deny** only; never a directory grant or a
  mode change. The command or path is cut after 12 lines or 700 characters,
  and the message says so. Control and direction characters are shown as
  escapes. Typed text never approves.
- Answers go the app's way (turn lock, then the same dispatch or
  `PermissionCoordinator::resolve`), and the continued turn's final answer is
  sent back.
- Button data is `r:<128 random bits>:<choice>`. A press is saved in
  `chat.json` before the offset moves and carried out once.
- When a request ends elsewhere (answered or decided in the app, turn stopped,
  daemon restarted, bot switched off or deleted, Telegram switched off or
  unlinked) the message is edited to say so and loses its buttons. A question
  survives a restart; a permission request does not. A request closed by a
  switch is not sent again when it is switched back on.

### Files from the user

- Photos and documents, with or without captions; an album is one message (it
  waits 1.5 s for the next part). At most 8 files, 20 MB each (the Bot API's
  download limit).
- Stored in the session's attachment directory, where app uploads live, and
  removed with the session. Images up to 10 MB are handed over like app
  attachments (the path on its own line); other files as a named path with a
  note that they are data. Telegram's file path is never used as a path.
- A personal bot's files go into its own folder instead ([`personal-bots.md`](personal-bots.md#telegram-step-2)); pictures are
  also kept as attachments.
- Voice messages are transcribed ([Voice messages](#voice-messages)). Video,
  video notes, audio files, stickers, locations, contacts and anything else get
  a one-line answer.

### Files from a bot

- `send_telegram` takes `files` (at most 10, 50 MB each; images up to 10 MB go
  as photos, the rest as documents). Each file counts against the rate limit.
- Only regular files inside the bot's project, its workspaces or mahcode's
  attachment directory, judged after resolving symlinks. Refused: the data
  directory outside those, `.env*`, keys, credential and database files and
  directories, files holding a private key or the bot token, and files with
  several hard links. One refusal sends nothing.
- In `ask` permission mode the user approves the files first (once).
- The name and content rules catch mistakes. They are not a sandbox: a bot with
  shell access can rename or encode a secret.

### Images in an answer

- `![alt](path or https URL)` in a turn's answer arrives as a photo with the
  alt as caption, between the text around it (`format_images.rs`,
  `reply_images.rs`). Images in code are text. At most 10 per answer.
- Local files pass the `send_telegram` checks above and, in `ask` mode, its
  approval; the text before the first one does not wait for it. PNG, JPEG, GIF
  and WebP; GIFs and images over 10 MB go as documents.
- `https` images are fetched by Telegram, never by the daemon. Other schemes
  are not sent.
- An image that cannot be sent leaves "alt: image could not be sent".
- An image `send_telegram` sent in the same turn is skipped.
- Only answers: `send_telegram` text and daemon notices keep images as links.
- As with text, the answer is forgotten before it is sent: a restart repeats
  nothing, but drops what had not been sent yet (including while waiting for
  an approval).

### `/stop` and the tool list

- `/stop` stops the current bot (or the one replied to) like the app's Stop,
  and only when something is running or on its way.
- `send_telegram` is listed for bots with Telegram on and for callers that
  cannot be identified. API-provider bots get its schema directly.

### Code

`telegram/`: `prompts.rs`, `requests.rs`, `files_in.rs`, `files_out.rs`,
`stop.rs`. Tests: `tests_prompts.rs`, `tests_permissions.rs`,
`tests_files_in.rs`, `tests_files_out.rs`, `tests_stop.rs`.

### Left out

Several people, groups, the other media above, "always allow" or mode changes
from Telegram, requests of worker sessions.

## Voice messages

Both Telegram bots. A `voice` message is turned into text on this computer and
delivered as a normal user message: the caption (or quoted reply) first, then
`[Voice message, transcribed: words may be misheard]` and the transcript. That
line is the only prompt text voice adds. The person gets `🎤 …` back (cut at
1000 characters) before the answer, and sees "typing" meanwhile.

### Behaviour

- Order within a chat session is kept: later messages wait for the transcript.
  One recording is transcribed at a time, across both bots.
- A spoken message answers an open question like typed text (also as a swipe
  reply). It never approves a permission request, and is never a command.
- Over 5 minutes (`voice::MAX_SECONDS`, or 10 MB), no speech, not set up, model file missing and
  failure each get a short answer; nothing is delivered. Audio files and video
  notes are not transcribed (they need further decoders).
- Audio stays in memory and is never written to disk. `chat.json` holds the
  file id until the transcript replaces it, so a restart delivers once. A
  recording whose transcription was cut off twice is given up with a message.
- A stop, unpairing or a switch turned off during transcription discards it.
- Private bots: the transcript is an ordinary message, hidden like typed text.
  No transcript or audio is logged.

### Speech recognition

A feature of the daemon, not of Telegram: `voice/` takes audio bytes and returns
the text, the duration or a typed error, holds the one queue every caller waits
in, and enforces the limit. Telegram's stated duration is checked before
downloading, the decoded length again afterwards. Wording, the marker and the
per-chat rules are in `telegram/`. The decoder reads Ogg/Opus only.


- **Parakeet TDT 0.6B v3** (default, 25 European languages, CC BY 4.0) through
  [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) (MIT),
  compiled into the daemon (cargo feature `voice`, on by default), CPU only.
  Building needs CMake and a C++ compiler. x86_64 needs AVX2/FMA/BMI2 (checked
  at run time); `.cargo/config.toml` turns off build-machine tuning.
- Runs on a thread of its own with at most 4 compute threads (half the cores),
  at normal priority: at low priority a 7 s clip took 6 to 18 s on a busy
  machine, against 1.6 s. Audio is given to the model in pieces of at most 60 s
  cut at pauses, which halves peak memory (1.2 GB against 2.2 GB for 5 minutes
  in one piece). There is a time limit, and the model is freed after 5 idle
  minutes.
- Opus is decoded by `opus-decoder` (pure Rust) and `ogg`; decoded audio is
  capped at 5 minutes and a decoder panic is a failed message.
- **Local server** instead: an OpenAI-compatible `/v1/audio/transcriptions`
  address and model name. Every address the name resolves to must be loopback;
  the connection is pinned to them, with no redirects or proxy. What that
  server does with the audio is its own business.

### Settings

Settings → Speech recognition (`SpeechRecognitionSection.tsx`), stored in
`<data_dir>/speech-recognition/`. The Telegram page only says whether voice
messages work, with a link there when they do not. The model comes from **Download** (485 MB from
Hugging Face at a pinned revision and SHA-256) or **a file on this computer**
(checked to be a Parakeet GGUF, only ever read). Known places of other programs
are offered. **Delete** removes mahcode's own download only. A Telegram message
never starts a download. **Test** transcribes a bundled sentence
(`voice/sample.ogg`, from FLEURS, CC BY 4.0).

Routes: `/api/v1/speech-recognition` (GET, PUT), `/model` (POST, DELETE), `/test`
(POST). No MCP tool changes them. Relay clients may read, download, delete and
test; `PUT` is `403 relay_forbidden`. As elsewhere, a bot with shell access can
call the local API.

Code: `crates/mahcode-server/src/voice/`, `telegram/voice_in.rs`,
`voice/routes.rs`; tests `tests_voice.rs` and `voice/*_tests.rs`.

## Personal bots: a second Telegram bot

### One connection, twice

`TelegramHandle` has a role (`roles.rs`), and the daemon runs one of each: own
token, `state.json`, offset, `chat.json`, poll loop, answer watcher and
problems, in `<data_dir>/telegram-personal/` (0700). `telegram/` and its file
format are unchanged, so an upgrade needs no relinking. Either works without
the other. The same Telegram bot (token or id) is refused in both places.

### Who hears what

Every message, file, answer and request goes to `Shared::recipients(bot)`: the
system bot returns its linked accounts for Project Bots only, the personal bot
the one account paired to that personal bot only. Delivery, button presses and
`/stop` check the same thing, also again after file downloads and between the
parts of a long message.

### Invitations and pairing (`pairing.rs`)

- `https://t.me/<bot>?start=<code>`: 128 random bits, single use, 7 days, one
  per bot (a new one replaces it), kept in `state.json` so it survives a restart.
- One person per bot, one bot per account. An account that is already paired is
  told so and nothing changes. A bad, used or expired link gets one plain,
  rate-limited answer; other messages from strangers get none.
- After pairing the bot greets by name and says the owner can read the chat.
- Unpair, disconnect and deleting the bot remove the pairing, its waiting
  messages and its open requests.

### Chat

- No bot list, `/bots` or name header. `/stop` and `/help` work.
- Questions have buttons. There are no permission requests.
- A scheduled run of the bot registers its ping as awaited (`scheduled.rs`), so
  its final answer is sent. It is never redelivered after a restart.
- The owner can type in the same chat. The answer sent to the person ends where
  their turn ends, so a later turn of the owner's is not sent. A message the
  owner steers into the person's running turn shares that turn's answer.
- `send_telegram` is offered to a paired bot, without approval prompts. Files
  come from its folder and its own attachments, or from elsewhere with that
  switch; secrets and mahcode's data are refused as for Project Bots.

### Routes (`/api/v1/telegram/personal/`)

`status`, `connect`, `disconnect`, `enabled`, `bots/{id}/invite` (POST, DELETE),
`bots/{id}/pairing` (DELETE). Status carries `bots` with each pairing and open
link. Relay clients may read it (links included), invite, cancel, unpair and
switch off; connect, disconnect and switching on are `403 relay_forbidden`.

UI: `frontend/src/components/telegram/`. Tests: `tests_personal*.rs`,
`answers_tests.rs`.
