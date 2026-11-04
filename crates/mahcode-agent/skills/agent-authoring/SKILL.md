---
name: agent-authoring
description: Create or update an agent profile in the requested harness and scope, using supported fields and a validated model.
---

# Agent authoring

Use this guidance when asked to create or change a reusable agent profile. The
agent runtime and profile format must match the user's request. If the user
means an agent for Mahcode, use Mahcode's format. Do not write a profile into a
different harness merely because its format looks similar.

## Research the requested work before drafting

- Establish the agent's intended users, subject, responsibilities, boundaries,
  and expected outputs. Research until the important subtopics, workflows,
  risks, and user constraints are covered; do not use an arbitrary source-count
  as a stopping rule. A profile should reflect the actual work, not just echo
  the requested role name.
- Closely study material relevant to that scope. Prefer primary and
  authoritative sources, including official documentation, standards,
  specifications, and the target project's own code and instructions. Check
  current or version-specific sources when behavior may change. Read enough
  surrounding context to understand source scope and conditions; do not rely
  on search snippets or isolated statements.
- For external or current research, use Mahcode's `web_search` to find sources,
  then `web_fetch` to read relevant full pages. Use bounded `web_crawl` only
  when following a site's relevant pages is useful. Researching local code,
  project instructions, or supplied material does not require web access.
- When the agent's `tools` allowlist is explicit and research is part of its
  role, include available web tool IDs such as `web_search` and `web_fetch`,
  with `web_crawl` when useful, subject to the parent's available tools. Do not
  imply the agent can access tools that are unavailable or denied. Disclose
  those limits and direct the agent to narrow or qualify its claims.
- Cross-reference core claims across independent authoritative sources, or
  verify them against primary sources such as specifications, source code, or
  direct behavior where available. Separate sourced facts from interpretation
  and recommendations, and never cite a source you have not read.
- Resolve conflicting sources by checking date, version, scope, and authority.
  If a conflict remains, make the uncertainty explicit in the profile or
  handoff instead of encoding one unsupported answer as fact.
- If relevant evidence is unavailable, state the limit, keep instructions
  within what is known, and identify what the agent should verify during its
  future task. Do not invent capabilities or domain rules.
- Use the research to write a thorough but focused profile tailored to the
  requested work: clear responsibilities, boundaries, workflow, evidence
  standards, and useful output format. Include source titles and stable links
  when they materially support the profile; avoid turning it into a general
  reference manual. Before finishing, compare the complete profile with both
  the research and the user's request. Confirm that important findings and
  constraints are represented without adding unsupported or unrelated rules.

## Choose the right scope and inspect configuration

- Project-local is the default. Confirm the active project root and create the
  profile in that project's agent directory. Use a personal/global directory
  only when the user explicitly requests it.
- Mahcode: for a local agent, write only to
  `<project>/.mc/agents/<name>.md`. Here “local” means inside the active
  project; “global” means under the user's home directory. The legacy
  `.mahcode/agents/` directory may still be discovered for compatibility, but
  never choose it as the destination for a newly authored profile. Global
  profiles live in `~/.config/mahcode/agents/`.
- OpenCode: project profiles use `.opencode/agents/` (and the legacy
  `.opencode/agent/`); user profiles use `~/.config/opencode/agents/`.
- Claude Code: project profiles use `.claude/agents/`; user profiles use
  `~/.claude/agents/`. Claude profile files may be nested below that directory.
- Codex: first inspect project `.codex/config.toml`, `.codex/agents/`, and each
  `config_file` referenced by the project config. Then inspect
  `~/.codex/config.toml` and its referenced files. Follow the declared
  `config_file` paths; do not assume an `agents/` directory is discovered
  without configuration.
- Before writing, inspect existing profiles and project instructions, check for
  a matching agent, and update it when appropriate. Use a safe lowercase
  kebab-case name. Resolve the active project root from the current workspace;
  never infer it from a parent directory or use the user's home directory for a
  project-local agent.

## Mahcode format

Mahcode profiles are Markdown with YAML frontmatter. Supported fields are
`name`, `description`, optional `model`, optional `mode` (`foreground` or
`background`), optional `tools`, optional Claude-compatible `disallowedTools`,
and optional `system_prompt`. If `system_prompt` is omitted, the Markdown body
is used as the instructions.

```markdown
---
name: rust-reviewer
description: Reviews Rust changes for correctness, safety, and missing tests.
mode: foreground
tools: [read, grep, glob]
---
Review the requested Rust changes. Return evidence-backed findings with file
and line references, ordered by severity.
```

For `tools` and `disallowedTools`, Mahcode accepts a YAML list or a
comma-separated string. Tool access is limited to tools available in the
parent session. Unknown or unavailable tool names fail closed with an error;
they do not silently grant all tools. Claude builtins `Read`, `Write`, `Edit`,
`Bash`, `Glob`, and `Grep` map to Mahcode's `read`, `write`, `edit`, `shell`,
`glob`, and `grep`. Mahcode tool IDs can be used directly.

This profile-file format flexibility does not apply to tool calls: the runtime
`spawn_agent.tools` parameter, when provided, must be a JSON array of strings
(for example, `["read", "write"]`). Omit `tools` to inherit the profile or
default tool set. Never pass a single string for this runtime parameter.

## Native formats for other harnesses

Use these formats only when the user asks for an agent for that harness:

- **OpenCode:** Markdown with YAML frontmatter in the project's
  `.opencode/agents/` or the user's `~/.config/opencode/agents/`. Check the
  installed OpenCode version's supported fields before relying on runtime-only
  options.
- **Codex:** TOML profiles referenced by `[agents.<name>] config_file` in the
  relevant `config.toml`. Keep the profile beside the project when requested
  and use the declared relative path. Follow that Codex version's profile
  schema rather than copying Mahcode fields.
- **Claude Code:** Markdown files with YAML frontmatter under `.claude/agents/`
  or `~/.claude/agents/`. Claude's own runtime supports fields such as `name`,
  `description`, `tools`, `disallowedTools`, and `model`; follow its current
  schema when creating a Claude-only profile.

Mahcode can discover Claude Code Markdown profiles and use their portable
`name`, `description`, prompt body, tool allowlist/denylist, and model field.
Mahcode maps only the listed Claude built-in tools and exact Mahcode tool IDs.
Claude model aliases (`sonnet`, `opus`, `haiku`) are not Mahcode model IDs:
never guess a conversion. A profile's model must be an exact ID in Mahcode's
configured catalog, or omitted/`inherit` to use the parent model. Claude-only
features such as permission modes, hooks, memory, skills, and MCP server
configuration are not reproduced by Mahcode; do not imply runtime parity.

## Model validation and dispatch

- Create and validate only the requested profile.
- Omit `model` unless the user requests a particular configured model. The
  child inherits the active parent model when no model is specified.
- Use the exact configured ID, including its provider prefix, such as
  `wirellm/main`. Do not substitute display names or aliases from another
  runtime. Check the available model catalog before writing or dispatching.
- For a Mahcode local agent, create the parent directory if needed and write to
  `<project>/.mc/agents/<name>.md` exactly. Do not use `.mahcode/agents/`
  for new files, even though older profiles there remain discoverable.
- After writing, verify the write tool succeeded, then read the file back and
  confirm its resolved path is beneath the active project root and its format
  and model match the selected harness. Never claim a profile was created based
  only on drafting its contents or attempting a write; report the exact verified
  canonical absolute filesystem path (for example,
  `/Users/.../project/.mc/agents/name.md`), never only a project-relative path.
  If writing or verification fails, report the failure instead.
- Agent authoring and agent execution are separate tasks. Do not create or
  perform the task described by the new agent, and do not dispatch/run the new
  agent, unless the user explicitly asks to run or test the agent or asks you
  to perform that task with it. Report the profile path and validation result.
