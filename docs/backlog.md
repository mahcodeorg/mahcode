# Backlog

## Agent profile authoring and project scope

**Status:** Open

**Delivered:** Mahcode now bundles `agent-authoring` as a normal `SKILL.md`
resource and exposes the generic `skill` tool to manager and child agents.
Agents can list skill metadata and load an exact skill by name on demand; skill
bodies do not enter the base system prompt. See
`crates/mahcode-agent/skills/agent-authoring/SKILL.md`.

When a user asks Mahcode to create an agent for a project, it must create the
profile in that project’s `.mc/agents/` directory. It must not write to an
ancestor workspace directory or a global agent directory unless the user
explicitly requests a personal/global agent.

Add a shipped, discoverable agent-authoring skill with the canonical profile
format, project-versus-global location rules, model selection guidance, and a
validation workflow. Keep the skill as reusable `SKILL.md` guidance rather
than embedding profile templates or model names in the agent tool. Before
spawning a newly created profile, validate that its model is an available
configured model ID (including provider/model routing), and report actionable
configuration errors without repeatedly retrying the same invalid profile.

Acceptance criteria:

- Project-scoped creation writes under the selected project root at
  `.mc/agents/<name>.md`.
- Global creation occurs only when requested, and uses the documented global
  location.
- The authoring skill explains the supported YAML frontmatter and
  `SKILL.md`-style skill discovery conventions with examples.
- Agents can discover and load relevant skills on demand through the generic
  `skill` tool without preloading every skill body into the system prompt.
- Model values are checked against configured model IDs before dispatch; the
  active parent model is inherited when no profile or request model is given.
- A regression test covers project-root selection and rejects an invalid
  model before child-session dispatch.

Codex comparison: Codex combines always-on `AGENTS.md` repository guidance,
task-specific reusable `SKILL.md` workflows, and optional custom agent
profiles. Its documented custom agent locations are `.codex/agents/<name>.toml`
for project agents and `~/.codex/agents/<name>.toml` for personal agents;
those profiles have required `name`, `description`, and
`developer_instructions` fields. Project configuration can set subagent
defaults, while the runtime resolves an explicit spawn model first, then
configured defaults, then the parent model. Mahcode should retain its own
profile format and `.mc/agents` convention, but ship equivalent authoring
guidance and validate against its configured model catalog.

Source: user report and screenshot from 2026-10-29; Codex documentation at
[Subagents](https://learn.chatgpt.com/docs/agent-configuration/subagents),
[Configuration reference](https://learn.chatgpt.com/docs/config-file/config-reference),
and [Skills](https://developers.openai.com/api/docs/guides/tools-skills).

## Provider retries: idle timeout, counter never resets on progress, linear backoff

**Status:** Open

Seen on 2026-11-15 with the llm_trading workers (wirellm/smart and wirellm/main, `golang-code` subagents).

**Symptoms.**
- Long steps keep failing with "provider stream sent no event for 60 seconds", most often while the model writes a
  big file in one `write` tool call.
- "Provider error, retry N/10" climbs across a step even though several stream attempts in between delivered events.
- Retries come back after only a few seconds. Several briefs died with "timed out" after about 20 minutes.

**Causes** (from reading `crates/mahcode-agent/src/runner.rs`):
1. **A 60s idle timeout kills working streams.**
   - `PROVIDER_STREAM_IDLE_TIMEOUT = 60s` (line 44).
   - Providers and gateways often buffer tool-call arguments and send no events while the model writes them. A large
     file write easily goes past 60s of silence, so the request is cut off even though the model is working.
   - The retry then restarts the whole generation from scratch, which can loop forever on the same large write.
2. **The retry counter is never reset on progress.**
   - `retry_count` is declared once per `run_step()` (line 729) and goes up on every stream error (line 810).
   - A stream that delivered minutes of tokens and then stalled counts the same as one that never answered.
   - So a long step uses up its `max_provider_retries` budget even though the provider is mostly healthy.
3. **The backoff is linear and short.**
   - `delay_seconds = retry_count + 2` (line 842) gives 3, 4, 5 … 12s, about 75s for all 10 retries.
   - It ignores `Retry-After` and is too short to ride out an upstream overload or restart.

**Proposed fix.**
- Make the idle timeout configurable, with a longer default of 180–300s. Or extend it while a tool call is
  streaming, and/or accept heartbeat or ping events from the provider.
- Reset `retry_count` whenever the failed stream received at least one event. Only consecutive no-progress failures
  count against the budget.
- Use exponential backoff with jitter (e.g. 5 → 10 → 20 → 40 → 60s cap), and honour `Retry-After`.
- Check with WireLLM whether tool-call argument deltas are streamed as they arrive or buffered. If they are
  buffered, that is the upstream cause of the 60s silences.

**Acceptance criteria.**
- A stream that emits events and then stalls does not consume a retry slot when the next attempt makes progress.
- The idle timeout is configurable, and a 3-minute tool-call stream with no deltas is not cut off at the default.
- The retry delays grow exponentially and are capped. A `Retry-After` header is respected.
- `runner_retry_tests.rs` covers progress-resets-counter, the configured timeout, and the backoff sequence.

## Personal bots for family, over a second Telegram bot

**Status:** Approved (2026-12-24). Step 1 (bot kind, folder, permissions) is built; see
[`plans/personal-bots.md`](plans/personal-bots.md), which wins where the text below differs. Telegram pairing is step 2.

**Why.** The user wants bots for their girlfriend and kid that do not mingle with the project bots. Each person chats with
their own bot on Telegram.

**Idea.**
- The app gets a **Personal bots** section next to Projects and Bots, with name, model and settings.
- Two BotFather bots: the current one stays with the owner and reaches all project bots. The second serves only personal
  bots. Everyone opens the same Telegram bot and reaches only their own personal bot.
- The owner asks their bot for a new personal bot and gets a single-use invite link to forward.
- A personal bot can pass a message to the owner.
- It runs on the user's own computer, not on the cloud server, because the better models are there.

**Must be locked down.** Assume that the person or the model will do something stupid by accident:
- No shell. File tools only inside the bot's own folder, checked after resolving symlinks.
- No access to projects, other bots and their transcripts, mahcode's settings and data, the owner's memories, MCP servers
  or the browser.
- An allowlist of tools, enforced by the daemon and not by the prompt: chat, the bot's own notes, reminders, files in its
  folder, a message to the owner. Anything new is off by default.
- Limits on messages and model use per person. Stricter rules for a child's bot.
- If a personal bot ever needs to run commands, use a real sandbox (for example `bwrap` on Linux). The working directory
  is not one: tools run as the daemon user (`docs/security.md`, "No sandbox for tools").

**Telegram today.** `telegram/poll.rs` accepts more than one linked account, but does not tie an account to a bot: a second person
would reach every bot with Telegram on, and bot messages go to all linked accounts. Do not link other people until this is
built. Existing Telegram design: [`plans/telegram.md`](plans/telegram.md).

**Left out.** Encrypted transcripts with a password: considered and dropped for now.

**Open.**
- Which engines can enforce the allowlist? Claude Code, Codex and Antigravity bring their own shell and file tools, so
  API models may be the only safe choice at first.
- Do the subscriptions allow use by other people?
- Can the owner read a personal bot's chat? If so, the bot should tell the person.
