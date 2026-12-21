# E1 — Server: workspaces, sessions, UI sync

| Field | Value |
|---|---|
| Owner | nchanged-agent |
| Branch | `epic/e1-server-workspaces` |
| Side | server |
| Depends on | E0 |
| Status | in progress |

Spec: [`../workspace-ui.md`](../workspace-ui.md) · Rules: [`../workspace-ui-epics.md`](../workspace-ui-epics.md)

## Units

- [x] **P1-U1** `db_migrations.rs`, `db_workspaces.rs` (+tests): `workspaces` table, project columns, `sessions.workspace_id`, `last_read_at`, `permission_mode`; backfill.
- [x] **P1-U3** `workspace_create.rs`, `workspace_remove.rs` (+tests): lifecycle §4.1 incl. copy/link, setup script, rollback; `.mahcode/workspace.toml` parser.
- [x] **P1-U4** `routes_workspaces.rs` (+tests): CRUD routes, events, discovery; rewire `/git/worktree` onto it.
- [x] **P1-U5** attention + unread: `SessionRecord.attention/unread`, `SessionAttentionChanged`, `POST /read`; `GET /api/host`.
- [x] **P1-U6** `ws.rs`: `watch{session_ids}` multi-subscription (+tests).
- [x] **P1-U7** `routes_ui_state.rs`, `db_layouts.rs` (+tests): §4.7 ui-state + layout documents, revisions, events.
- [x] **P1-U8** session move between workspaces (§4.5) (+tests).
- [x] **P7-U1** `create_session` / `subagent` `workspace` option, lineage fields (+tests).
- [x] **P7-U2** `messages.origin_session_id`; "Task from" / "Message from" rendering. (server half; rendering is E6/E7)

## Done when

Workspace CRUD, attention/unread, multi-watch WS, ui-state/layout sync and session move live on the daemon with tests; frontend fixtures match real responses.
