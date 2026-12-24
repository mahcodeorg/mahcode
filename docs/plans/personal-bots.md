# Personal bots

A personal bot is a bot that belongs to a person instead of a project. Step 1 (built) adds the kind, its folder and its
permission switches. Step 2 (not built) reaches each bot over a second Telegram bot.

## What is built

- `bots.kind` is `project` or `personal`; existing bots are `project`. Both use the same bot code.
- Each personal bot owns one project marked `projects.kind = 'personal_bot'`, so sessions, files, attachments and
  schedules work unchanged. It is left out of project lists and pickers.
- Its folder is new (`~/mahcode-bots/<name>`, or under `MAHCODE_BOTS_DIR`) or an existing one. Deleting the bot keeps
  the files. A folder can be deleted only when mahcode made it and the user ticks the box.
- Apps: a **Personal** tab with a "Personal bots" list. The bot overview and settings are the shared ones, with a
  folder row and a Permissions page. `PersonalBotRows.tsx` is where a personal overview would plug in.
- No review panel, branch picker, permission-mode picker, agent mailbox or Telegram page.
- HTTP: `POST /api/personal-bots`, `GET /api/bot-permissions?model=`, `DELETE /api/bots/{id}?delete_folder=true`.
- Code: `crates/mahcode-server/src/personal/`.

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

## What step 2 needs

- A second Telegram bot token and poller. Today's owner bot lists only project bots and refuses Telegram settings on a
  personal one; keep it that way.
- Single-use invite links, and a table tying a Telegram account to one personal bot. Route both directions by it:
  today bot messages go to every linked account.
- A way for a personal bot to pass a message to the owner (a new tool, listed in `guard.rs` and `native.rs`, or it
  stays off).
- Limits on messages and model use per person, if wanted.
- Decide whether the owner can read a personal bot's chat, and have the bot say so.
