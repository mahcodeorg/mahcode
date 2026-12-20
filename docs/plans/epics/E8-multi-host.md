# E8 — Frontend: multi-host & palette

| Field | Value |
|---|---|
| Owner | _unclaimed_ |
| Branch | `epic/e8-multi-host` |
| Side | frontend |
| Depends on | E4 |
| Status | not started |

Spec: [`../workspace-ui.md`](../workspace-ui.md) · Rules: [`../workspace-ui-epics.md`](../workspace-ui-epics.md)

## Units

- [ ] **P8-U1** concurrent host connections in the client (`store/hosts.ts`), host headers.
- [ ] **P8-U2** ⌘K palette across hosts.
- [ ] **P8-U3** status bar host/quota/relay items finalized; `ServerTabs` retired on desktop (kept on mobile).

## Done when

Several daemons open at once with host headers; ⌘K across hosts; status bar final; `ServerTabs` retired on desktop.
