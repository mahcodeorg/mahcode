# E5 — Frontend: tabs & split panes

| Field | Value |
|---|---|
| Owner | nchanged-agent |
| Branch | `epic/e5-tabs-splits` |
| Side | frontend |
| Depends on | E4 `AppShell` (P2-U5); real sync after E1 P1-U7 |
| Status | in progress |

Spec: [`../workspace-ui.md`](../workspace-ui.md) · Rules: [`../workspace-ui-epics.md`](../workspace-ui-epics.md)

## Units

- [x] **P3-U1** `layout/model.ts` + reducer (+tests): open/close/move/split/ratio/MRU; sync client for `/layout` with debounce, revision rebase, live apply of remote changes.
- [x] **P3-U2** `MahcodeSocket` ref-counted watch set (+tests).
- [x] **P3-U3** `SessionPane` extraction from `SessionView` (prop-driven, own watch).
- [x] **P3-U4** `TabStrip.tsx`, `TabGroupView.tsx`, `SplitView.tsx` with drag-to-split.
- [x] **P3-U5** `lib/keymap.ts` + shortcuts §8; mobile single-pane fallback.

## Done when

Tabs + splits + keyboard map, layout synced through the daemon, mobile single-pane fallback. Milestone review (layout, clipping, keyboard).
