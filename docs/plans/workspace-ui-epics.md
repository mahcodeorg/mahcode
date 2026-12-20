# Workspace UI — epics for parallel work

Companion to [`workspace-ui.md`](workspace-ui.md). It regroups the delivery plan (§11, P1–P9)
into **epics that separate people or accounts can run at the same time** with minimal merge
conflicts. Unit IDs (`P1-U3` etc.) refer to §11 of the spec; the spec stays the source of
truth for *what* each unit does. This file only decides *who can work on what, in which
order, and which files they own*.

Status: **plan, not started** · Date: 2026-12-20 · Board: [`epics/`](epics/README.md) (claim an epic there)

---

## 1. Dependency picture

```text
                 E0 Contract (1–2 days, one owner)
        ┌──────────┬──────────┼──────────┬──────────┬──────────┐
        ▼          ▼          ▼          ▼          ▼          ▼
   E1 Server   E2 Git     E3 Perms   E4 Shell   E6 Chat    (spike P5-U1
   workspaces  review     & files    & sidebar  & composer  inside E3)
        │      server        │          │          │
        │          │         │          ▼          │
        │          │         │      E5 Tabs &      │
        │          │         │      splits         │
        │          ▼         │          │          │
        │      E7 Review panel & worker UI ◄───────┘
        ▼                    ▲
   (P7 server units) ────────┘
                                    E8 Multi-host & palette (after E4)
```

- **E0 is the only hard gate.** Once the API contract is merged, server and frontend epics
  build against it independently (frontend against fixtures, server against tests).
- Everything else starts in parallel right after E0, except **E5** (needs E4's `AppShell`),
  **E7** (needs E2 routes + E4 right-panel slot + E1 lineage fields) and **E8** (needs E4).

## 2. Epics

| Epic | Scope (spec units) | Side | Starts after | Size |
|---|---|---|---|---|
| **E0 Contract** | Freeze JSON shapes and routes of §4.1–§4.5, §4.7 (ui-state/layout documents) and events; TS mirrors in `frontend/src/api/types.ts` + fixtures; migration numbering slots for E1/E2/E3 | both | — | S |
| **E1 Server: workspaces & sessions** | P1-U1, U3, U4, U5, U6, U7 (ui-state/layout sync), U8 (session move); P7-U1, U2 | server | E0 | L |
| **E2 Server: git & review** | P1-U2 (`git_runner`), P6-U1, U2, U3, U4 | server | E0 | L |
| **E3 Permissions & files** | P5-U1 spike, P5-U2, P5-U4 (`/files` + `@` popover) | server + small FE | E0 (spike: now) | M |
| **E4 Shell & sidebar** | P2-U1…U6 | frontend | E0 | L |
| **E5 Tabs & splits** | P3-U1…U5 | frontend | E4 `AppShell` (P2-U5); real sync needs E1 P1-U7 (fixtures until then) | L |
| **E6 Chat & composer UI** | P4-U1…U3, P5-U3, P5-U5 | frontend | E0 | M |
| **E7 Review panel & worker UI** | P6-U5, U6; P7-U3 | frontend | E2 routes, E4 right-panel slot, E1 lineage | M |
| **E8 Multi-host & palette** | P8-U1…U3 | frontend | E4 | M |
| P9 | Later (dictation, TUI, cleanup policy…) | — | — | — |

Suggested staffing for 4 parallel streams: **A** = E0 → E1 → (P7 server), **B** = E2 → E3,
**C** = E4 → E5 → E8, **D** = E6 → E7.

## 3. File ownership (conflict rules)

Each epic owns its new files outright. Shared files have one owner; everybody else touches
them only in a small, separate commit announced to that owner.

| Shared file | Owner | Rule for others |
|---|---|---|
| `crates/mahcode-server/src/db_migrations.rs` | E1 | E2 (`review_notes`) and E3 (`permission_mode`) add **their own** `migrate_<name>` function in a new file and register it with one line; slots fixed in E0 |
| `crates/mahcode-server/src/routes.rs` (router) | E1 | one `.merge(...)`/`.route(...)` line per new routes module; rebase, never reorder |
| `crates/mahcode-server/src/ws.rs` | E1 (P1-U6) | read-only for others |
| `frontend/src/api/types.ts` | E0, then E1 | additive only; new types go in `api/workspaces.ts`, `api/gitReview.ts`, `api/permissions.ts` |
| `frontend/src/components/layout/Workspace.tsx` | E4 | E5/E7/E8 plug in through slots E4 exposes (`main`, `rightPanel`, `statusBar`) |
| `frontend/src/components/session/SessionView.tsx`, `Composer.tsx` | E6 | E5 extracts `SessionPane` (P3-U3) **after** E6 P4-U1 lands, or coordinates the extraction with E6 first |
| `docs/STATE.md` | everyone | each epic appends under its own `### Workspace UI — E<n>` heading; no edits to other headings |
| `VERSION`, `BUILD_NUMBER` | release manager only | epics never bump versions (AGENTS.md §5) |

## 4. Working agreement across accounts and people

- **Branch per epic:** `epic/e<n>-<slug>` (e.g. `epic/e2-git-review`), worktree per epic.
  Units are committed on the epic branch with the usual gates (AGENTS.md §4) and merged to
  `main` by rebase **per unit or per small batch**, not at the end of the epic. Long-lived
  epic branches rebase on `main` daily.
- **Contract changes after E0** go through a short PR touching only the contract files
  (`api/*.ts` mirrors + the spec section) so every epic sees the change at once.
- **Frontend epics never wait for the server:** they use fixtures from E0 and a fake
  `MahcodeSocket`; wiring to the real daemon is a final unit inside each epic.
- **Security review** (spec §11 milestone) is attached to E2 before its routes reach
  `main`: argv-only git calls, path traversal on `path=`, branch-name validation.
- **Milestone reviews:** after E5 (layout, clipping, keyboard) and after E2 + E7 (review loop
  end to end).
- **Reference app:** paths in spec Appendix A; copy information architecture, never code or
  names (AGENTS.md §3E, `./scripts/check-naming.sh`).

## 5. Decisions (spec §12, 2026-12-20)

| Decision | Lands in |
|---|---|
| Default permission mode `full-access` | E3 (P5-U2), E6 (picker default) |
| Tasks row deferred to P9 | no epic |
| Sessions can move between workspaces when not running | E1 (P1-U8); drag-and-drop UI in E4 |
| Full server-side UI/layout sync, GUI is a thin client | E1 (P1-U7) server, E4 sidebar prefs, E5 layout sync client |

Still open: **permission "ask" for external engines** — blocks only E3 P5-U2, answered by
the P5-U1 spike, which can start immediately.
