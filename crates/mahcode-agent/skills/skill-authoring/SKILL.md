---
name: skill-authoring
description: Create or update a Mahcode skill with valid discovery metadata and project-local placement.
---

# Skill authoring

Use this guidance when asked to create or update a reusable skill for Mahcode.
If the user names another harness, inspect that harness's current skill format
and locations instead of assuming Mahcode compatibility.

## Create a project skill

- Confirm the active project root from the session workspace. Project-local is
  the default; use a global location only when explicitly requested.
- Create the skill at `<project>/.mc/skills/<name>/SKILL.md`.
- Use a safe lowercase name made of letters, numbers, hyphens, or underscores.
  The YAML frontmatter `name` must exactly match the containing directory.
- Include a concise, non-empty `description` in YAML frontmatter. Write the
  skill body as focused instructions for when and how to perform its workflow.
- Check for an existing matching skill first; update it when appropriate.
- Keep the skill independently loadable. Do not add its full instructions to
  the base system prompt or another skill.

## Validate and report

After writing, inspect the complete `SKILL.md` and validate its frontmatter,
directory/name match, description, and project-local path. Confirm Mahcode can
discover it with the `skill` tool's list action and load it by exact name when
those tool actions are available. Do not perform the workflow described by the
new skill unless the user also asks for that task. Report the path and any
validation that could not be performed.
