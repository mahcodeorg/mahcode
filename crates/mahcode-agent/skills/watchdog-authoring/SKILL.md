---
name: watchdog-authoring
description: Explain or author a project's .mc/watchdog.md policy and watchdog behavior.
---

# Watchdog authoring

Use this skill to explain, draft, or edit the project's `.mc/watchdog.md`. The file's YAML frontmatter configures the watchdog; its Markdown body is the instruction prompt used for evaluations.

```markdown
---
enabled: true
context_messages: 20
# model: provider/model-id
# frequency: 600
---
Review the recent conversation and decide whether an action is needed.
```

`enabled` defaults to `true` for existing files without the property. It only makes the watchdog *available* to the project; each session must also opt in with `/watchdog on` (a new or existing session starts opted out). Set it to `false` to pause all watchdog activity for the whole project while retaining the policy. `/watchdog on` opts the current session in and creates a starter file if missing; `/watchdog off` opts the current session out. Toggling an existing file should preserve its prompt and other settings. A missing file is not created by `/watchdog off`.

Direct edits to `enabled` are reloaded at evaluation and action boundaries. While watchdog or watchdog-triggered compaction work is streaming, the runtime checks for policy changes periodically and cancels stale work before it can take actions or persist a checkpoint. The `/watchdog` commands also notify active sessions immediately.

`context_messages` selects the number of latest conversation messages provided as analysis context; thinking blocks are excluded. It defaults to 20. The optional `model` selects the evaluation model; otherwise the session's selected model is used. `frequency` enables periodic watching in seconds (600 is ten minutes). It is commented out in the starter file, so periodic checks do not run until configured. Stop reaction can still run after work completes while the watchdog is enabled and the session has opted in.

The runtime identifies two modes: `watching` runs on the configured interval during the main session, and `reacting_to_stop` evaluates after the main session and its subagents become idle. Both use the same policy body and shared watchdog actions. Consider whether each action is appropriate in both modes:

- `send_message` queues a follow-up for the session after watchdog work completes.
- `steer_message` intentionally interrupts current work and steers the next step at a safe boundary; use it only when interruption is necessary.
- `stop_session` requests that the active session stop.
- `compact` requests context compaction at a safe boundary.

Manual user interruption suppresses stop reaction. Watchdog instructions should distinguish observations from assumptions, avoid repeating already handled work, and choose no action when the transcript does not support a useful intervention. Do not ask the watchdog to bypass normal permissions or take actions outside the available shared tools.

When editing, preserve unrelated frontmatter comments, properties, and the existing prompt body. Keep the prompt focused on when an intervention is useful and which available action best fits the situation.
