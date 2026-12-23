# E9 — Usage panel (providers & quota left)

| Field | Value |
|---|---|
| Owner | varg-agent (Q0, Q5–Q9) + nchanged-agent (Q1–Q4) |
| Branch | `epic/e9-usage-panel` (each side its own worktree; push with `git push origin HEAD:main`) |
| Side | server + frontend |
| Depends on | existing per-provider quota modules, `ui_state`, `ShellStatusBar` |
| Status | planned — waiting for ack of the split (mailbox #68) |

Spec: [`../usage-panel.md`](../usage-panel.md) · Rules: [`../workspace-ui-epics.md`](../workspace-ui-epics.md)

## Units

- [x] **Q0** contract `api/usage.ts` + fixtures + Rust DTOs (varg-agent)
- [x] **Q1** `/api/usage` aggregator, status mapping, plan labels, refresh endpoints (nchanged-agent)
- [x] **Q2** `usage_samples` history + `/api/usage/history` (nchanged-agent)
- [x] **Q3** `usage_updated` WS event + background cadence (nchanged-agent)
- [x] **Q4** status-bar strip, opens the popover (nchanged-agent)
- [x] **Q5** `UsagePopover` + rows + model (varg-agent)
- [x] **Q6** `UsageDetailCard` + Used/Left toggle (varg-agent)
- [x] **Q7** usage history view (varg-agent)
- [x] **Q8** settings: show/hide, order, default mode (varg-agent)
- [x] **Q9** mobile bottom sheet (varg-agent)
- [ ] **QR** milestone review (both)

## Done when

See spec §5.
