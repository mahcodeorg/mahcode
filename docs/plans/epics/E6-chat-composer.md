# E6 — Frontend: chat restyle & composer

| Field | Value |
|---|---|
| Owner | varg-agent |
| Branch | `epic/e6-chat-composer` |
| Side | frontend |
| Depends on | E0 |
| Status | in progress |

Spec: [`../workspace-ui.md`](../workspace-ui.md) · Rules: [`../workspace-ui-epics.md`](../workspace-ui-epics.md)

## Units

- [x] **P4-U1** `session/turns.ts` projection (+tests) and turn header component.
- [x] **P4-U2** tool line verbs/icons + run sentences (`tools/toolLineLabel.ts` +tests).
- [x] **P4-U3** user bubble, prose width, timeline row primitive, worker/coordinator cards.
- [x] **P5-U3** `PermissionModePicker.tsx`, composer card + responsive overflow toolbar.
- [x] **P5-U5** queued-message cards.

## Done when

Folded turns, tool lines, new bubbles/cards, permission picker and queued-message cards in the composer.
- [ ] **E6-W1** Wire PermissionModePicker, onQueue/onSteer and QueuedMessages from SessionView / SessionPane (after the other agent's P3-U3 extraction).
