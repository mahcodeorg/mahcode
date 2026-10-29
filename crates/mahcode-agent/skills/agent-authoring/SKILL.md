---
name: agent-authoring
description: Create, inspect, or update Mahcode agent profiles in the correct project or personal location, with valid model configuration.
---

# Agent profile authoring

Use this workflow when creating or changing a reusable Mahcode agent profile.

## Choose the right scope

- Treat project scope as the default. Resolve the selected project root and put
  profiles in `<project>/.mc/agents/<name>.md`.
- Use `~/.config/mahcode/agents/<name>.md` only when the user explicitly asks
  for a personal or global agent.
- Never infer that an ancestor workspace directory is the project root. Check
  the active project path before writing.
- Before creating a Codex-related profile, inspect project `.codex/config.toml`,
  `.codex/agents/`, and any agent files referenced by that config; then inspect
  the user-level `~/.codex/config.toml` and referenced files. Follow declared
  paths rather than assuming an `agents/` directory is discovered.

## Check existing configuration

Inspect existing agent profiles and relevant project instructions before
writing. Prefer extending a matching project profile over creating a duplicate.
Keep profile names safe, use lowercase kebab-case, and make the YAML `name`
match the profile's directory/file naming convention.

## Profile format

Mahcode profiles are Markdown with YAML frontmatter. Supported fields are
`name`, `description`, optional `model`, optional `mode` (`foreground` or
`background`), optional `tools` (allowed tool names), and optional
`system_prompt`. Text after the frontmatter is used as the system prompt when
`system_prompt` is omitted.

```markdown
---
name: rust-reviewer
description: Reviews Rust changes for correctness, safety, and missing tests.
mode: foreground
tools:
  - read
  - grep
  - glob
---
Review the requested Rust changes. Return only evidence-backed findings with
file and line references, ordered by severity.
```

## Model selection

- Omit `model` unless the user asks for a specific configured model. The child
  inherits the active parent model when the profile does not specify one.
- If a model is requested, use its exact configured ID, including the provider
  prefix, such as `wirellm/main`. Do not guess aliases such as `main`, display
  names, or model IDs from another runtime.
- Check the configured model catalog before writing or dispatching the profile.
  If the requested model is not configured, explain the exact available
  choices and stop retrying the same invalid profile.

## Validate and report

After writing, verify the file exists under the selected project root, parse
its YAML frontmatter using the repository's profile rules, and verify any
explicit model ID against the configured catalog. Then dispatch the new agent
with a small, task-specific prompt and report its session/result to the user.
