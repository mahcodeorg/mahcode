# E2 — Server: git engine & review

| Field | Value |
|---|---|
| Owner | _unclaimed_ |
| Branch | `epic/e2-git-review` |
| Side | server |
| Depends on | E0 |
| Status | not started |

Spec: [`../workspace-ui.md`](../workspace-ui.md) · Rules: [`../workspace-ui-epics.md`](../workspace-ui-epics.md)

## Units

- [ ] **P1-U2** `git_runner.rs` (+tests): timed git helper, porcelain parsers (status v2, worktree list).
- [ ] **P6-U1** `routes_git_review.rs`: status/diff/stage/unstage/discard (+tests).
- [ ] **P6-U2** commit, commit-message drafting, push.
- [ ] **P6-U3** PR + checks via `gh` (+tests with a fake `gh` on PATH), checks → fix prompt.
- [ ] **P6-U4** `review_notes` table + routes + send formatting (+tests).

## Done when

Git status/diff/stage/commit/push/PR/checks and review notes routes with tests; security review passed (argv-only git, `path=` traversal, branch-name validation).
