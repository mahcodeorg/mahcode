---
name: skill-authoring
description: Create or update a Mahcode skill with valid discovery metadata and project-local placement.
---

# Skill authoring

Use this guidance when asked to create or update a reusable skill for Mahcode.
If the user names another harness, inspect that harness's current skill format
and locations instead of assuming Mahcode compatibility.

## Research the subject before drafting

- First establish what the skill should help with, who will use it, and the
  expected result. Research until the important subtopics, workflows, risks,
  and user constraints are covered; do not use an arbitrary source-count as a
  stopping rule or turn a short request or unverified outline directly into a
  skill.
- Study the relevant source material closely. Prefer primary and authoritative
  sources, such as official documentation, standards, specifications, or the
  project's own code and instructions. Check current or version-specific
  sources whenever behavior may have changed. Read enough surrounding context
  to understand a source's scope and conditions; do not rely on search snippets
  or isolated statements.
- For external or current research, use Mahcode's `web_search` to find relevant
  sources, then `web_fetch` to read the full pages. Use bounded `web_crawl` only
  when following a site's relevant pages is useful. Local code, project
  instructions, and other supplied material do not require web research.
- If a needed research tool is unavailable or denied, do not imply you used it
  or claim the research is complete; disclose the limitation and narrow or
  qualify the skill accordingly.
- Cross-reference core claims across independent authoritative sources, or
  verify them against a primary source such as a specification, source code, or
  direct behavior where available. Keep source-backed facts, interpretation,
  and recommendations distinct. Do not cite a source you have not read.
- When sources conflict, check their dates, versions, scope, and authority. Use
  the source that applies to the user's target; if the conflict remains,
  describe the uncertainty and avoid presenting either claim as settled.
- If useful evidence is unavailable, state what could not be verified and
  narrow the skill's claims accordingly. Do not fill gaps with invented
  behavior or generic assumptions.
- Keep research focused on the intended use. Turn the verified material into
  concise, actionable steps, decision points, and checks rather than a broad
  subject overview. Include source titles and stable links near relevant
  guidance, or in a short references section when several sources shape the
  skill. Before finishing, check the complete skill against the research and
  the user's request: cover the supported findings and constraints without
  adding unsupported or unrelated instructions.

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
