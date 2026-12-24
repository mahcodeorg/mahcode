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
| Files elsewhere on the computer (needs the one above) | off |
| Run commands | off |
| Search and read the web | on |
| Control the browser | off |
| Reminders and schedules (its own) | on |
| Remember things (own notes and Bot Context) | on |
| Work with mahcode (projects, sessions, other bots, shared memories) | off |
| Other MCP servers | off |

With commands on, the file limits cannot hold. The UI says so. This is not a sandbox.

A session started by a personal bot, and any subagent, carries the same switches (`sessions.restricted_by_bot_id`).
A change applies from the next message. Unlisted tools are off.

## How each engine enforces them

mahcode's own tools are filtered by the daemon for every engine (`guard.rs`): what is off is not listed, is refused when
called, and arguments are narrowed to the bot's own schedules, notes and folder.

| Engine | How | Cannot enforce | Checked |
| --- | --- | --- | --- |
| API models | The daemon builds the tool list; file tools refuse paths outside the folder | nothing | real model |
| Claude Code | `--tools`, `--allowedTools`, `--setting-sources ""`, `--strict-mcp-config`, own `--mcp-config` | nothing | real model |
| Antigravity | `--settings` allow and deny rules, without `--dangerously-skip-permissions` | web search stays; some browser tools may stay | `agy` alone, not through mahcode |
| Codex | `sandbox_mode`, `web_search`, `approval_policy` | reading outside the folder, commands, the user's MCP servers | not run (not installed) |

The settings page shows the engine's note next to the switch.

## Telegram (step 2)

- Settings → Telegram has a **System bot** (Project Bots, unchanged) and **Personal bots**: a second BotFather bot.
- One person per bot and one bot per Telegram account, joined by a single-use link that lasts 7 days.
- A paired bot gets `send_telegram` (no switch) and one charter line. Its scheduled runs are answered to its person.
- Images in an answer arrive as photos, within the bot's folder limits ([`telegram.md`](telegram.md#images-in-an-answer)).
- The owner can read the chat in the app, and the greeting says so. What the owner types there is answered there only.
- Unpairing or deleting the bot ends access at once. A turn already running finishes, but nothing more is sent.

## Not built

- A way for a personal bot to pass a message to the owner (a new tool, listed in `guard.rs` and `native.rs`, or it
  stays off).
- Limits on messages and model use per person.
- Groups, several people per bot, voice.
