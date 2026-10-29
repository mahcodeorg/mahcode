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
