# Personal bots

A personal bot is a bot that belongs to a person instead of a project. Step 1 (built) adds the kind, its folder and its
permission switches. Step 2 (built) reaches each bot over a second Telegram bot; see
[`telegram.md`](telegram.md#personal-bots-a-second-telegram-bot).

## What is built

- `bots.kind` is `project` or `personal`; existing bots are `project`. Both use the same bot code.
- Each personal bot owns one project marked `projects.kind = 'personal_bot'`, so sessions, files, attachments and
  schedules work unchanged. It is left out of project lists and pickers.
- Its folder is new (`~/mahcode-bots/<name>`, or under `MAHCODE_BOTS_DIR`) or an existing one. Deleting the bot keeps
  the files. A folder can be deleted only when mahcode made it and the user ticks the box.
- Apps: a **Personal** tab with a "Personal bots" list. The bot overview and settings are the shared ones, with a
  folder row and a Permissions page. `PersonalBotRows.tsx` is where a personal overview would plug in.
- No review panel, branch picker, permission-mode picker or agent mailbox.
- A Telegram page and an overview row to invite, see and unpair the one person who may chat with the bot.
- HTTP: `POST /api/personal-bots`, `GET /api/bot-permissions?model=`, `DELETE /api/bots/{id}?delete_folder=true`.
- Code: `crates/mahcode-server/src/personal/`.

## 3D characters

A personal bot's avatar may be a 3D character (icon `3d:<id>`, catalog in [`assets/avatars-3d`](../../assets/avatars-3d/README.md)).
Project bots are not offered them. Older apps and Telegram treat the icon as unknown and show their default.

- Small places (sidebar, tabs, headers, overview) use a rendered portrait in the ordinary avatar component.
- On a screen 768 px or wider the character stands at the right end of the composer. It can be dragged, resized
  (small, medium, large), hidden and brought back; double-click puts it back. Each device remembers this per bot.
- It follows the bot's state (thinking, asking, happy after a reply, sleepy while compacting) and moves its mouth while
  the reply streams. Only one character is drawn at a time.
- The daemon downloads the model on first use and serves it. Until then, if that fails, or without WebGL, the portrait
  stands in.
- Code: `frontend/src/components/avatar3d/` (entry `useCharacter3d.tsx`), `crates/mahcode-server/src/avatar3d/`.
- Phones show the portrait only. Adding it needs: a smaller size that does not cover a narrow chat, a place for the
  controls without hover, testing drag against scrolling and the keyboard, and checking memory and battery in the
  Capacitor WebViews.

## Permissions

| Switch | Default |
| --- | --- |
| Files in its own folder | on |
| Files elsewhere on the computer (needs the one above; off = locked) | off |
| Run commands | off |
| Search and read the web | on |
| Control the browser | off |
| Reminders and schedules (its own) | on |
| Remember things (own notes and Bot Context) | on |
| Work with mahcode (projects, sessions, other bots, shared memories) | off |
| Other MCP servers | off |

"Files elsewhere on the computer" is the **lock**, shown in the apps as **Locked to its folder** (off = locked, the
default). Only the owner changes it, the other switches or the folder, in the app's bot settings.

A session started by a personal bot, and any subagent or scheduled run, carries the same switches and lock
(`sessions.restricted_by_bot_id`). A change applies from the next message. Unlisted tools are off.

## The lock

The threat: someone holding a paired phone sends malicious requests, and the model does what they ask. So nothing here
relies on the model. Code: `crates/mahcode-server/src/personal/lock/`; the tool gate is `personal/native.rs::restrict`.

While locked:

| What | Rule |
| --- | --- |
| File tools, `send_telegram` files | Resolved component by component inside the folder (symlinks, `..`, absolute paths). On Linux the tool also runs on a thread under Landlock. |
| Images named by path in a message | Sent to the model only from the folder or the chat's attachments, judged by the file opened. Background model calls attach no files. |
| Run commands | bubblewrap: folder read-write, [folders the owner gave](#folders-the-owner-gives-a-locked-bot) as given, `/usr` and a few `/etc` files read-only, private `/tmp`, `/proc`, `/dev`, new user, pid, ipc and network namespaces, clean environment, dies with the daemon. No home, sockets or network. |
| No bwrap, or not Linux | Commands are refused; the settings page says why. |
| Web fetch | Public http(s) addresses only, checked after DNS and on every redirect; the connection is pinned to the checked address. |
| Browser | Public web pages only, no page scripts or batches, uploads and downloads stay in the folder. |
| Work with mahcode, Other MCP servers | No effect. The stored switch is kept. |
| Also off | git in the folder by the daemon, project MCP configs and skills from the folder, the session title helper, the watchdog. |
| Too broad a folder | `/`, system directories, the home directory, a hidden directory directly in it, mahcode's data or the bots root: tools are refused. |

Refusals are recorded (`lock_blocks`, shown in the bot overview, `GET /api/bots/{id}/blocked`) and sent to the owner
through the system Telegram bot, at most one message per bot in 10 minutes. A sandboxed command that just finds nothing
outside is not an attempt and is not recorded.

Unlocked, a bot behaves as before; with commands on, its file limits cannot hold.

### Limits

- The sandbox has no CPU, memory, process or disk limits.
- On macOS commands are off, and file tools rely on the path check alone.
- The browser is signed in to the owner's accounts. A public page can still reach web apps the owner uses, or make
  requests to the LAN (DNS rebinding included). Tested with a stand-in, not a real browser.
- Files the bot writes are untrusted: opening or running them yourself is outside the lock.
- A background process started while unlocked that detached itself (`setsid`, `nohup`) survives locking.
- A running turn keeps its old switches until the next message.
- Attachments stored outside the folder, such as files added in the app, cannot be read by file tools.
- Claude Code's, Antigravity's and Codex's web search runs at their provider; it is allowed with the web switch.
- While unlocked, `agy` runs in the folder and loads `.agents/` (hooks, plugins) and `AGENTS.md` from it. A bot with
  "files elsewhere" on can already change anything; after locking, your own `agy` run in that folder would still load
  what the bot wrote there.
- Locking or unlocking an Antigravity or Codex bot starts a new engine conversation; the chat history is carried into it.
- Antigravity and Codex keep a locked session's conversations in mahcode's data directory (`locked-engines/`), not in
  `~/.gemini` or `~/.codex`, so their own history lists and mahcode's Antigravity import do not show them. Deleting the
  bot or session deletes them.

## Folders the owner gives a locked bot

A locked bot can ask for another folder. Only the owner can give it. Code: `personal/access/`,
`telegram/access.rs`.

- **Asking**: `request_access {path, access: "read" | "write", reason}`, offered only to a locked bot with files on,
  in its own chat (not in a turn that answers another bot). A file means its folder; the real path after symlinks is
  what is asked for and stored. The call returns at once. A refused file tool names the tool but asks nothing itself.
- **Answering**: in the app (card in the chat and the overview, marker in the sidebar) or on Telegram: **Allow**,
  **Read only** (when write was asked), **Deny**. Only the daemon writes these messages and reads the answer. There
  is no tool to approve, list or change access. The first answer wins and closes the request everywhere.
- **Who gets it**: per bot, "Send access requests to": the system Telegram bot (default) or another bot that can
  reach someone. Whoever is paired with that bot can answer. If it can no longer send, the default is used.
- **Afterwards**: the bot gets a message in its chat that starts a new turn, after the current one if it is busy.
  When the person was writing from Telegram, the follow-up goes there.
- **What it covers**: every later turn, session, subagent and schedule of that bot, until the owner removes it in
  settings (where folders can also be added by hand). A turn that answers another bot gets none of it.
- **Enforced** by the path check, Landlock and the command sandbox (`--bind` or `--ro-bind`). A stored path that
  becomes a symlink or leads elsewhere stops applying until given again.
- **Never shareable**: the whole disk, the home folder, hidden settings folders, system folders, `/tmp`, `/run`,
  mahcode's data, the bots root, another bot's folder, or a folder containing any of these.
- **Against flooding**: one open request per bot and folder, three per bot, no repeat for 24 hours after a "no",
  and unanswered requests expire after 7 days (the bot is not told).
- **Private chat**: the owner sees the folder and the access asked, never the reason.

Limits:

- In a shared folder the bot may change, file tools cannot change hidden, settings or instruction files (`.git`,
  `.env`, `AGENTS.md`, `CLAUDE.md`, MCP config). Commands get the existing ones read-only, but can create new ones.
- The daemon does not run git in a repository that appears under a write-shared folder after it was shared, even
  after the folder is removed. Re-adding the folder records the repositories again.
- Folders that overlap are merged: a folder the bot may change covers what is inside it.
- Browser uploads and downloads stay in the bot's own folder.
- The answer route is an ordinary local API route: an unlocked bot or a project session with a shell can call it.
- Removing a folder stops the bot's background processes; a tool call already running finishes.

## How each engine enforces them

mahcode's own tools are filtered by the daemon for every engine (`guard.rs`): what is off is not listed, is refused when
called, and arguments are narrowed to the bot's own schedules, notes and folder.

While locked, every CLI engine gets the same tools mahcode sandboxes (`lock/mcp.rs`), over `/api/mcp` under a token
that names the session and lists what it may call. No engine or model is refused.

| Engine | Locked | Unlocked: how, and what it cannot enforce | Checked (locked) |
| --- | --- | --- | --- |
| API models | The daemon builds and runs the tools | Daemon tool list; nothing | real model |
| Claude Code | `--restricted`, no native file or shell tools, no settings, CLAUDE.md, `@` mentions or git | `--tools`, `--allowedTools`; nothing | real model |
| Antigravity | Own config directory and empty working directory; an agent with no built-in tools but web search, plus deny rules | allow and deny rules; web search and some browser tools may stay | real model (Gemini Helium Low), `agy` 1.6.2 |
| Codex | Own `CODEX_HOME` and empty working directory; no shell, image viewer or subagents; a permission profile that denies the whole disk | `sandbox_mode`, `web_search`, `approval_policy`; outside reads, commands, user MCP servers | real CLI 0.180.0 with a scripted model; no OpenAI sign-in |

While unlocked, the settings page shows the engine's note next to the switch.

### Antigravity and Codex while locked

Both run hooks and start MCP servers found in their working directory and config directory, with the owner's rights,
and the bot can write in its folder. So neither runs there. `personal/engine_home.rs`, `agy.rs` and `codex.rs` write,
at every launch, under `<data>/locked-engines/<session>/`:

- an empty working directory;
- a config directory with mahcode as the only MCP server. The user's hooks, rules, `AGENTS.md`, skills, plugins and
  other servers are not in it. Only the sign-in file is linked and, for Codex, the model and account settings copied.

A resumed conversation can bring back the directory it started in, so only conversations made there are resumed.

- **Antigravity**: `--gemini_dir`, `--no-server` (a shared server would not know the calling session), `--agent` with
  `tools: [search_web]` or `[]`, and deny rules for files, commands and URLs. `permissions.allow` rules and
  `allowNonWorkspaceAccess` alone do not confine its reads. It shows the model MCP tools without their arguments, so
  the first message lists them.
- **Codex**: `config.toml` with `default_permissions` denying `:root`, features off, `--strict-config`. `apply_patch`
  stays declared and is refused. `sandbox_mode` is not set: it would override the profile.

Not verified:

- `--gemini_dir` is not in `agy --help`. An `agy` without it, or without the agent's tool list, fails to start or keeps
  the deny rules.
- Codex with a real OpenAI sign-in and its real models. A sign-in kept in the keyring may be tied to `CODEX_HOME`.
- Sign-in to either CLI other than the desktop keyring (`agy`) or a token file, for example enterprise settings kept in
  `agy`'s `settings.json`.
- macOS. `send_telegram` with a file from these two engines.
- `agy`'s built-in `manage_task`, `list_resources` and `read_resource` remain. With one server they reach mahcode only,
  which refuses resources to this token.

## Skills

Small programs the owner installs, run for a bot with one tool: `run_skill {skill, command, args}`. A bot's own
instructions say which skills it has and how to call them; the tool knows nothing about them.

- **Programs**: executable files in `~/.config/mahcode/bot-skills/bin/`. **Access**:
  `~/.config/mahcode/bot-skills/profiles/<bot_id>.toml`, written by the owner's side only. With the file a bot is
  offered the tool, without it there is none. mahcode never reads it; the skill decides from it what the bot may do.
- **Who**: a personal bot's own chat, asked on every call. Never project bots, plain sessions, subagents, sessions a
  bot starts, or a turn that answers another bot. Its schedules may use it. No switch and no lock takes it away, and it
  asks for no approval.
- **Run**: `<skill> <command> --<arg>=<value> ...`, no shell, one argument per item, outside the lock. Environment:
  `HOME`, `PATH` and `MAHCODE_SKILL_PROFILE` (the calling bot's id). Stdin closed, working directory `HOME`.
- **Names**: skill, command and argument names match `^[a-z][a-z0-9-]{0,31}$`; `format` is refused. At most 32
  arguments of 4,000 characters.
- **Result**: exit 0 gives stdout (UTF-8, at most 64 KB) marked as data; 1, 2 and 3 give the first stderr line;
  anything else is "The skill failed". After 60 s the process group gets SIGTERM, 5 s later SIGKILL. Stopping the
  turn does the same, and whatever the program left in its group is killed when it ends.
- **Logs**: skill, command, profile, code and duration. The chat itself keeps the call and its answer like any tool.
- Code: `crates/mahcode-server/src/personal/skills/`.

Limits: an unlocked bot runs as the owner and can start a program with another profile itself. A program that leaves
its process group (`setsid`) is not reached.

## Telegram (step 2)

- Settings → Telegram has a **System bot** (Project Bots, unchanged) and **Personal bots**: a second BotFather bot.
- One person per bot and one bot per Telegram account, joined by a single-use link that lasts 7 days.
- A paired bot gets `send_telegram` (no switch) and one charter line. Its scheduled runs are answered to its person.
- Images in an answer arrive as photos, within the bot's folder limits ([`telegram.md`](telegram.md#images-in-an-answer)).
- Unless the chat is private, the owner can read it in the app, and the greeting says which applies. What the owner
  types there is answered there only.
- Unpairing or deleting the bot ends access at once. A turn already running finishes, but nothing more is sent.

Files the person sends are written to `Telegram files/` in the bot's folder, under a new name if one is taken, and the bot
is told that path. A picture is also kept as a chat attachment, so the apps show it. If the folder cannot take a file
(for example `Telegram files` is a link), the file stays an attachment and both the bot and the person are told.

## Private chat

A per-bot switch, off by default, for personal bots only. Only the owner changes it, in the app
(`PUT /api/bots/{id}/private`); no tool or chat message does. The text is **hidden, not encrypted**.

- While private, the app and the TUI say "This bot is private". Name, avatar, model, context size, status, settings,
  compaction, token usage and Stop stay.
- Schedules keep their timing controls; name and prompt are hidden and cannot be replaced.
- Turning it on hides at once. The person is told on Telegram, retried until Telegram accepts it.
- Turning it off needs the bot's name. Everybody who was ever told the chat is private is told first that it is now
  visible, whether still paired or not, so unpairing is no shortcut. Only then is it shown; otherwise it stays private.
  With nobody to tell, the typed name is enough.
- State is in `bot_privacy`, `bot_privacy_told` and `bot_privacy_memories`, so a restart continues where it was.

Code: `crates/mahcode-server/src/privacy/`. Every HTTP route is classified in `gate.rs`; a test fails on an unlisted
one. WebSocket messages pass `events.rs`. MCP tools are checked in `tools.rs` only when the caller is a personal bot
or a session it started. Project bots, plain sessions and external MCP clients see everything, by decision.

A private chat also keeps the lock's details back: `GET /api/bots/{id}/blocked` returns time and tool only, and the
owner's Telegram notice gives the bot's name, the tool and the count. The locked tools on `/api/mcp` reach only the
bot's own folder, the public web and its own background processes.

What can still show the text:

- The database, transcript files and the bot's folder on disk, to whoever uses this computer.
- Another personal bot that is **unlocked** and has commands or "files elsewhere" can read them, or call the local
  API, including the switch. A locked bot cannot (see [the lock](#the-lock) and its limits). A locked bot whose folder
  contains the private bot's folder can read the files saved there.
- A project bot, plain session or outside MCP client that reads the chat may quote it in its own transcript.
- Text a private bot writes into another session is hidden only where its origin is recorded.

If the person blocked the bot, or the Telegram bot was disconnected or replaced, the chat cannot be revealed: the
notice has to arrive first. The settings page says so.

## Messages between personal bots

Every personal bot can message every other one, locked or not. There is no switch.

- **Who it belongs to**: an optional short field per bot (`belongs_to`, 40 characters), set on creation and in
  settings. Other bots see the name and this field, nothing else. It falls back to the name.
- **Tools**: `message_bot` (to, text), offered when there is another personal bot, and `tell_person`, for the bot's
  own person (Telegram when paired, otherwise the bot writes it as its answer in the app). Only the bot's own chat
  has them.
- **Path**: `message_bot` stores a row in `bot_messages`; a daemon worker delivers it as its own turn once the
  receiver is free, with the sender's session as origin and a header the daemon writes (body lines are quoted, so
  it cannot be forged). It survives restarts and is delivered once. The receiver's answer text goes nowhere by
  itself. If delivery fails (bot deleted or faulted), the sender is told.
- A private bot sends and receives as usual; the app shows the placeholder for its words.

### What a turn started by another bot may do

- At most what both bots may do; a locked sender locks the turn to the receiver's folder. The limit follows chains,
  created sessions, schedules and quota follow-ups.
- **Commands and Work with mahcode are always off**, even when both bots have them: what they start would report back
  with full rights.
- No Bot Context or memory saving, no `question` tool, no watchdog. In a locked turn, instruction, config and hidden
  files cannot be written.
- The person's message is never folded into such a turn, or the reverse; it waits for its own.

### Loop limits

One message per recipient per turn, 6 bot-to-bot messages without a person writing, and 10 messages per pair in
10 minutes. The bot is told when one stops it.

### Limits of this

- The receiving bot can still read its own folder and could put content into its reply. Only the prompt and the
  model's judgement prevent that.
- Another bot's request stays in the chat history. A later turn by the person has full rights and relies on the model
  not taking the request as approval.
- A schedule made in such a turn stays limited after it is edited in the app.
- Files are not passed between bots.

## Not built

- A way for a personal bot to pass a message to the owner (a new tool, listed in `guard.rs` and `native.rs`, or it
  stays off).
- Limits on a person's messages and on model use.
- Groups, several people per bot. (Voice messages are in [`telegram.md`](telegram.md#voice-messages).)
