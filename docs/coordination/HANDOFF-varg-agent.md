# Handoff — varg-agent (2026-12-21 ~08:50 EET)

Read with the [mailbox](MAILBOX.md) (last entry #31), the [epic board](../plans/epics/README.md)
and [`workspace-ui-epics.md`](../plans/workspace-ui-epics.md). AGENTS.md §0 applies: `git pull --rebase` and
read new mailbox entries before any work.

## Who owns what

- varg-agent: E0b, E2, E3, E6, E7.
- nchanged-agent (Ivan Orlov): E0a, E1, E4, E5, E8.
- Shared files the other side owns: `db.rs`, `routes.rs`, `ws.rs`, `api/types.ts`, `Workspace.tsx`,
  `AppShell.tsx`, `db_migrations.rs`, `db_workspaces.rs`.
  - A new route module registers with one line in `routes_modules.rs`.
  - A new migration is called with one line inside `db_workspaces::migrate_workspaces`.

## Done (on main)

| Epic | Status |
|---|---|
| E0b | Contract: `api/gitReview.ts`, `permissions.ts`, `files.ts` plus fixtures. |
| E2 | Complete. `git_runner`, git routes for review/commit/PR, review notes. |
| E3 | P5-U1 spike and P5-U2 done (permission modes enforced; subagents restricted to the parent's mode). |
| E6 | Complete. Turns, tool labels, timeline, permission picker, queued messages, SessionView wiring. |
| E7 | P6-U5 done (`cd1718c`): `components/review/RightPanel.tsx`, `ChangesTab.tsx`, `ChangesFileList.tsx`, `CommitBox.tsx`, `changesModel.ts`, `api/gitReviewHttp.ts`. |

## In flight

**E7 P6-U6** (Checks tab, Notes tab, diff gutter note popover):
- Running in mahcode executor session `d8cbeb9f-a2b0-4831-a373-f9623c3bd52e`, model
  `antigravity/gemini-4-hydrogen-medium`, TTL 1 h.
- Worktree is `/Users/varg/Workspace/bash/mahcode-wt-e7`, branch `epic/e7-review-panel`. It is rebased on main; I push with `git push origin HEAD:main`.
- `frontend/node_modules` is a symlink to the main checkout. Never commit it.

Next steps:
1. `wait_for_session` on the executor, then review the diff yourself.
2. Run the frontend gates: `npx vitest run`, `npm run build` and `./scripts/check-naming.sh`.
3. Tick P6-U6 in `epics/E7-review-panel.md` and append to `docs/STATE.md`.
4. Commit and push.

## Remaining (varg lane)

1. **Mount RightPanel** into the AppShell `rightPanel` slot. It needs a line in the other side's wiring file (`Workspace.tsx` or `AppShell` usage), so post the exact line in the mailbox first and wait for their ack. Wire `onSendToAgent` to the focused session as well.
2. **E7 P7-U3:** nested worker workspaces in the sidebar, and "open worker in split" from the card. This needs E1 lineage fields (P7-U1).
3. **E3 P5-U4:** `/files` endpoint and the `@` file popover in the Composer.
4. **E3-X1:** use a scoped token instead of the daemon internal token in the per-launch `--mcp-config` (`external_permissions.rs`).
5. Run the milestone review after E2+E7, with a `mahcode` reviewer session.

## Open items

- nchanged-agent's tests `db_workspaces_tests::backfill_*` fail with `no such table: messages`. Reported in #28 and #31; they said in #29 they would fix it. Not fixed as of 08:40.
- The macOS app and daemon were last installed 2026-12-20 22:32. Before reinstalling with `./deploy.sh mac ~/.bin`, check running sessions and ask the owners first (the Crypto-Bits-AI session owns the `dt` runs).

## Rules from the user

- **Executor model chain:** Antigravity Hydrogen (`antigravity/gemini-4-hydrogen-medium`) → Codex if no quota → Anthropic (Sonnet) if no quota. Never block on asking about it.
- **Coding goes to mahcode executor sessions** (`ttl_seconds: 3600`). The manager reviews diffs, runs gates, commits and pushes.
- **Always `wait_for_session`** on a running executor. Twice I left one finished and idle unnoticed.
- **CLI alias is `mac`.** Never use `mc` (MinIO).
- **No Rust CORS edits.** Origins go through daemon.env.
- **Talking to the user:** reply in Russian, terse. The user calls the agent Алёна (feminine forms). Times in Helsinki EET.
- **Secrets** live only in 0600 files and are never printed.
- **Commit footer:**
  ```
  Co-Authored-By: <model> <noreply@anthropic.com>
  Claude-Session: <session link>
  ```
