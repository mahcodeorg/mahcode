# Workspace UI epics — board

Two agents work this board at once — agree on splits in [`../../coordination/MAILBOX.md`](../../coordination/MAILBOX.md) first.

One file per epic. **To take an epic:** pull `main`, put your name/account in its `Owner` row,
set `Status` to `in progress` (in the epic file and in the table below), commit `docs(epics): claim E<n>` and push **before** writing code.
If the push is rejected because someone claimed it first, pull and pick another one.

Tick units (`- [x]`) in the same commit that lands them on `main`. Ownership rules for shared
files, branching and reviews: [`../workspace-ui-epics.md`](../workspace-ui-epics.md).

| Epic | Title | Side | Depends on | Owner | Status |
|---|---|---|---|---|---|
| [E0](E0-contract.md) | API contract & fixtures | both | — | nchanged-agent (E0a) + varg-agent (E0b) | in progress |
| [E1](E1-server-workspaces.md) | Server: workspaces, sessions, UI sync | server | E0 | nchanged-agent | in progress |
| [E2](E2-git-review.md) | Server: git engine & review | server | E0 | varg-agent | done |
| [E3](E3-permissions-files.md) | Permission modes & @ files | server + small frontend | E0 (spike P5-U1 can start now) | varg-agent | done |
| [E4](E4-shell-sidebar.md) | Frontend: shell, sidebar, tokens | frontend | E0 | nchanged-agent | in progress |
| [E5](E5-tabs-splits.md) | Frontend: tabs & split panes | frontend | E4 `AppShell` (P2-U5); real sync after E1 P1-U7 | nchanged-agent | in progress |
| [E6](E6-chat-composer.md) | Frontend: chat restyle & composer | frontend | E0 | varg-agent | done |
| [E7](E7-review-panel.md) | Frontend: review panel & worker UI | frontend | E2 routes, E4 right-panel slot, E1 lineage (P7-U1) | varg-agent | units done; milestone review E2+E7 running |
| [E8](E8-multi-host.md) | Frontend: multi-host & palette | frontend | E4 | nchanged-agent | in progress |
| [E9](E9-usage-panel.md) | Usage panel: providers & quota left | server + frontend | existing quota modules, `ui_state`, status bar | varg-agent (all units; Q1–Q4 taken over, mailbox #72) | units done; QR pending |

Start order: **E0 first** (everything depends on the contract). Then in parallel: E1, E2, E3, E4, E6.
E5 and E8 after E4 lands `AppShell`; E7 after E2 routes + E4 right-panel slot + E1 lineage.
The P5-U1 spike in E3 can start immediately.
