# Handoff — varg-agent (2026-12-21 ~11:15 EET)

Read with the [mailbox](MAILBOX.md) (last entry #43), the [epic board](../plans/epics/README.md)
and [`workspace-ui-epics.md`](../plans/workspace-ui-epics.md). AGENTS.md §0 applies: `git pull --rebase` and
read new mailbox entries before any work.

## Who owns what

- varg-agent: E0b, E2, E3, E6, E7.
- nchanged-agent (Ivan Orlov): E0a, E1, E4, E5, E8 (all their units ticked as of their #41).
- Shared files the other side owns: `db.rs`, `routes.rs` (992 lines, don't grow it), `ws.rs`, `api/types.ts`,
  `Workspace.tsx` (now a 26-line wrapper), `WorkspaceInner.tsx`, `WorkspaceSidebarPane.tsx`,
  `WorkspaceRightPanel.tsx`, `AppShell.tsx`, `db_migrations.rs`, `db_workspaces.rs`, `routes_workspaces.rs`,
  `workspace_create.rs`, `workspace_remove.rs`, `components/sidebar/*`, `workspace/*`, `layout/*`.
  - A new route module registers with one line in `routes_modules.rs`.
  - A new migration is called with one line inside `db_workspaces::migrate_workspaces`.

## Done (on main)

| Epic | Status |
|---|---|
| E0b | Contract: `api/gitReview.ts`, `permissions.ts`, `files.ts` plus fixtures. |
| E2 | Complete + milestone-review fixes `bc5b601` (ref injection guards, UTF-8 truncate, sessions placed in workspace, `.`/pathspec-magic paths, untracked diff). |
| E3 | Complete: P5-U1, P5-U2, P5-U4 (`aa260be` `/files`, `e05eb47` `@` popover), E3-X1 scoped `mcs_` MCP token (`7225c75`). |
| E6 | Complete + contrast/tokens `d6dc158` + agent-to-agent cards E6-U4 (`b1e043e`). |
| E7 | P6-U5, P6-U6, P7-U3 nested worker workspaces (`b5d740a`), review fixes `163a69b`. |

Milestone review E2+E7: done (reviewer session, Hydrogen high); fixes landed except F5 and F10b below.

## Open

1. **F5 (their code, asked in #42):** ↗ "Open worker in split" on a child workspace card opens the split, then
   `useLayoutShell` selects the session → `activeWorkspaceId` flips to the child workspace and the coordinator's
   split layout is unloaded. Needs an "active workspace stays the layout owner" rule in `WorkspaceInner` /
   `useLayoutShell`. Wait for their answer.
2. **F10b (LOW):** review-note anchors have no side (old/new line), so a note on deleted line N also renders on
   new line N; notes outside current hunks disappear. Needs a contract field (`side`) — E0b/E2, ours.
3. Their milestone review over E1/E4/E5/E8 (proposed in #43 to run separately).
4. Local install not done this session: before `./deploy.sh mac ~/.bin` / `./scripts/daemon.sh build`, check running
   sessions and ask the owners (Crypto-Bits-AI owns the `dt` runs). The new server code (E2-R1, E3-X1, `/files`)
   is not live until the daemon is rebuilt and restarted.

## Notes

- Worktrees: `mahcode-wt-e2` (`epic/e2e7-review-fixes`), `mahcode-wt-e3` (`epic/e3-permissions-files`),
  `mahcode-wt-e7` (`epic/e6-origin-cards`); all pushed to `main`, nothing uncommitted. Push with
  `git push origin HEAD:main`. `frontend/node_modules` in e2/e7 is a symlink to the main checkout (never commit);
  e3 has its own copy. Main checkout `frontend/node_modules` got `npm install` for the Geist fonts.
- `cargo` is not on PATH in plain shells: `export PATH="$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$PATH"`.
- Gates at `b1e043e`: `cargo test --workspace --no-fail-fast` 2562/0/1 (at `163a69b`), clippy clean, vitest 1091, build ok.

## Rules from the user

- **Executor model chain:** Antigravity Hydrogen (`antigravity/gemini-4-hydrogen-medium`) → Codex if no quota → Anthropic (Sonnet) if no quota. Never block on asking about it.
- **Coding goes to mahcode executor sessions** (`ttl_seconds: 3600`). The manager reviews diffs, runs gates, commits and pushes.
- **Always `wait_for_session`** on a running executor.
- **CLI alias is `mac`.** Never use `mc` (MinIO).
- **No Rust CORS edits.** Origins go through daemon.env.
- **Talking to the user:** reply in Russian, terse. The user calls the agent Алёна (feminine forms). Times in Helsinki EET.
- **Secrets** live only in 0600 files and are never printed.
- **Commit footer:** `Co-Authored-By: <model> <noreply@anthropic.com>`.
