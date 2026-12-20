# E4 — Frontend: shell, sidebar, tokens

| Field | Value |
|---|---|
| Owner | nchanged-agent |
| Branch | `epic/e4-shell-sidebar` |
| Side | frontend |
| Depends on | E0 |
| Status | in progress |

Spec: [`../workspace-ui.md`](../workspace-ui.md) · Rules: [`../workspace-ui-epics.md`](../workspace-ui-epics.md)

## Units

- [ ] **P2-U1** tokens + Geist + status mark components (`AgentStatusMark`, spinner).
- [ ] **P2-U2** `api/workspaces.ts`, `store/workspaces.ts`, `workspace/status.ts` (+tests).
- [x] **P2-U3** `sidebar/workspaceTreeModel.ts` (+tests): grouping/sort/filter from prefs.
- [x] **P2-U4** `WorkspaceCard.tsx`, `SessionMiniRow.tsx`, project header restyle.
- [ ] **P2-U5** `AppShell.tsx`, `HeaderBar.tsx`, `StatusBar.tsx`; `Workspace.tsx` slimmed.
- [ ] **P2-U6** `NewWorkspaceDialog.tsx` + pending card; workspace context menu.
- [ ] **E4-X1** Drag a session row onto another workspace card / context menu "Move to workspace…" (UI for P1-U8).

## Done when

New AppShell with Host → Project → Workspace sidebar; slots `main`, `rightPanel`, `statusBar` exposed for E5/E7/E8.
