---
name: compact-authoring
description: Author or validate a project's .mc/compact.md compaction settings and continuation prompt.
---

# Compact authoring

Use this skill only to explain, draft, or edit `.mc/compact.md`. It does not run compaction or change runtime settings outside that file.

The file starts with YAML frontmatter and a Markdown prompt body:

```markdown
---
model: provider/model-id
context_limit: 250000
---
Write the compaction instructions here.
```

Both settings are optional. `model` is an explicitly configured model ID used only to synthesize checkpoints; when omitted, the active runner model is used. `context_limit` is an absolute positive token estimate, not a percentage. Omit it or leave it empty to use 80% of the active model's reported context window. If that metadata is unknown, automatic threshold compaction stays disabled until a limit is configured.

The Markdown body replaces the built-in compaction prompt. A useful prompt asks for a concise continuation checkpoint covering the user's objective, constraints and decisions, completed work, recent changes and observations, active state and blockers, and concrete next steps. It should preserve important paths, identifiers, and verified versus unverified outcomes. It should not ask the compacter to use tools or take external actions.

When authoring, preserve existing agent profile instructions. Compaction is an auxiliary request; its continuation instruction is added to runtime context and never replaces the manager or subagent's core prompt.
