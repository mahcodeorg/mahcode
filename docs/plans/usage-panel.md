# Usage panel — providers and quota left

Status: planned (2026-12-23). Epic: [E9](epics/E9-usage-panel.md). Owners: varg-agent + nchanged-agent.
Reference screenshots (user-provided): [`usage-panel/ref-used.png`](usage-panel/ref-used.png),
[`usage-panel/ref-left.png`](usage-panel/ref-left.png).

## 1. Goal

One place that answers "how much quota do I have left, per provider, and when does it reset".

- **Status-bar strip**: `Used`/`Remaining` label, then one item per provider: icon + percent (`97%`), or a ⚠
  glyph when the provider failed; trailing ↻ refresh. Click anywhere on the strip opens the popover.
- **Popover "Usage · all agents"** anchored to the strip:
  - header: title, ↻ refresh all, ⚙ settings (which providers to show, order);
  - one row per provider: icon, `Name · Plan` (`Codex · Plus`, `Claude · Ultra`), time to the headline
    window's reset (`3d 20h`), thin bar, percent, `›`;
  - grouped providers show their groups inline (`Claude/GPT 100% · Gemini ▬ 22%`);
  - failed providers show the state text instead of the bar: `Refresh failed`, `Sign-in expired`,
    `Not configured`; a provider-local ↻ appears next to the name when a refresh is possible;
  - footer rows: **Usage details & history ›** and **Manage accounts ›** (v2, see §6).
- **Detail card** opens to the right on hover / `›` / ArrowRight: provider icon + name, `Updated just now ↻`,
  one block per account/group ("System default") with every window: `5h · resets in 3h 37m`,
  `Weekly · resets in 3d 20h`, a full-width bar and percent; a **Used ⇅ / Left ⇅** toggle (tooltip
  "Show remaining usage" / "Show used usage") that flips the whole UI (strip, rows, card) between used and
  remaining. Bar colour by *used* fraction: green < 80 %, amber 80–95 %, red ≥ 95 % (existing
  `quotaTone`).
- Keyboard: popover is a menu (↑/↓ rows, → opens card, ← / Esc closes), focus returns to the strip.

## 2. What exists today (reuse, don't rewrite)

| Piece | Where |
|---|---|
| Per-provider snapshots `{available, stale, fetchedAt, error, groups[{displayName, buckets[{window, remainingFraction, resetTime, multiplier}]}], notes}` with caching/backoff | `crates/mahcode-server/src/{claude,codex,antigravity,opencode}_quota.rs`, routes `GET /api/{antigravity,claude,codex,opencode}/quota` |
| Codex plan (`plan_type`), Claude sign-in / token-expired errors, OpenCode Go plan caps | same files |
| Frontend model + formatting (`quotaRows`, `formatResetIn`, `bucketLabel`, `bucketTone`) | `frontend/src/session/quotaModel.ts` |
| Status-bar meters (worst bucket per provider) and polling | `frontend/src/components/shell/quotaMeter.ts`, `frontend/src/workspace/useProviderQuotas.ts`, `components/layout/useStatusBarData.ts` |
| Settings → Quota tab, session overview quota section | `components/settings/quota/QuotaTab.tsx`, `components/session/overview/QuotaSection.tsx` |
| Synced UI prefs (`ui_state`), status-bar item hiding | `frontend/src/api/uiState.ts` (`PanelPrefs.status_bar_hidden`) |
| Provider icons | `components/session/ModelPicker*.tsx` |

## 3. Contract (unit Q0 — lands first, both sides ack)

New TS contract `frontend/src/api/usage.ts` (pure types + route builders) mirrored by Rust DTOs in
`crates/mahcode-server/src/usage_overview.rs`:

```ts
type UsageProviderId = 'claude' | 'codex' | 'antigravity' | 'opencode-go';
type UsageStatus = 'ok' | 'stale' | 'refresh_failed' | 'sign_in_required' | 'not_configured';

interface UsageWindow {
  id: string;              // "5h" | "weekly" | bucketId
  label: string;           // "5h", "Weekly"
  used_fraction: number;   // 0..1 (server converts from remainingFraction)
  resets_at: string | null;
  multiplier?: string | null;
}
interface UsageGroup { label: string; windows: UsageWindow[] }   // "System default", "Claude/GPT", "Gemini"

interface ProviderUsage {
  id: UsageProviderId;
  label: string;           // "Codex"
  plan: string | null;     // "Plus", "Ultra", "Go"
  status: UsageStatus;
  message: string | null;  // human text for non-ok states, never a secret
  fetched_at: string | null;
  can_refresh: boolean;
  groups: UsageGroup[];
  headline: { group: string; window_id: string } | null;   // what the row/strip shows (most constrained)
}

GET  /api/usage                    → { providers: ProviderUsage[] }            // cached, cheap
POST /api/usage/{provider}/refresh → ProviderUsage                             // bypasses cache, rate-limited 1/30 s
POST /api/usage/refresh            → { providers: ProviderUsage[] }
GET  /api/usage/history?provider=&window=&since= → { points: [{ t, used_fraction }] }
WS   usage_updated { provider }    // after any background or manual refresh
```

UI prefs (additive in `ui_state.prefs`): `usage: { mode: 'used' | 'left', hidden: UsageProviderId[], order: UsageProviderId[] }`.

Status mapping rules: provider not configured → `not_configured` (hidden by default in the strip);
auth errors (Claude "not signed in", "token expired", Codex/Antigravity 401) → `sign_in_required`;
last fetch failed but cached data exists → `stale` with data; failed and no data → `refresh_failed`.
Headline window = the window with the highest `used_fraction`; ties → the shortest window.

## 4. Units

| Unit | What | Owner | Depends |
|---|---|---|---|
| **Q0** | Contract: `api/usage.ts` + fixtures (`test/fixtures/usage/*.json`: all ok, stale, failed, sign-in, grouped antigravity) + Rust DTOs; this spec updated | varg-agent | — |
| **Q1** | Server aggregator `usage_overview.rs` + `routes_usage.rs` (one line in `routes_modules.rs`): maps the 4 snapshots to `ProviderUsage`, status mapping, plan labels (Codex `plan_type`, Claude subscription tier from the credentials file if present, OpenCode Go plan), headline; `GET /api/usage`, refresh endpoints with rate limit. Old per-provider routes stay. | nchanged-agent | Q0 |
| **Q2** | History: `usage_samples(provider, group, window_id, used_fraction, resets_at, sampled_at)` table (migration via `migrate_workspaces` slot), sample on every successful fetch (dedupe: skip if same value < 5 min), 30-day retention, `GET /api/usage/history` | nchanged-agent | Q1 |
| **Q3** | `usage_updated` WS event + background refresh cadence (reuse existing probe intervals) | nchanged-agent | Q1 |
| **Q4** | Status-bar strip in `ShellStatusBar`: icons + % (mode-aware), ⚠ for failed, ↻, click → opens popover; replaces the current `quotaMeter` items; respects `prefs.usage.hidden` | nchanged-agent | Q0 (fixtures), Q5 for the popover mount |
| **Q5** | `components/usage/UsagePopover.tsx` + `UsageRow.tsx` + `usageModel.ts` (format reset-in, tone, mode flip): rows, error states, grouped inline summary, header refresh/settings, footer links, keyboard menu behaviour | varg-agent | Q0 |
| **Q6** | `components/usage/UsageDetailCard.tsx`: groups × windows, Used/Left toggle writing `prefs.usage.mode`, "Updated … ago ↻", per-provider refresh | varg-agent | Q5 |
| **Q7** | `components/usage/UsageHistory.tsx` ("Usage details & history"): per provider/window line chart 7/30 days from Q2, opened as a dialog or main-area tab | varg-agent | Q2, Q5 |
| **Q8** | Settings: show/hide + reorder providers, default mode — fold into the existing Settings → Quota tab | varg-agent | Q5 |
| **Q9** | Mobile: popover becomes a bottom sheet; strip collapses to the worst provider | varg-agent | Q5, Q4 |
| **QR** | Milestone review (one reviewer session per side) | both | all |

Parallelism: after Q0 is acked, Q1→Q2/Q3 (server) and Q5→Q6 (frontend, on fixtures) run at the same time.
Q4 can start on fixtures and mount the popover as soon as Q5 exports it.

## 5. Done when

- Strip shows every configured provider with the right percent and flips with Used/Left everywhere.
- Popover rows match the reference: plan, reset-in, bar, percent, error states; detail card shows all windows.
- Manual refresh works per provider and for all, never more than once per 30 s per provider.
- History chart shows at least the last 7 days for each window that has samples.
- Gates green on both sides; tests: status mapping (each error kind), headline choice, mode flip, keyboard nav,
  stale-response handling, rate limit.

## 6. Out of scope for v1

- **Multiple accounts per provider** ("Add another account…", "Manage accounts…"): needs account storage and
  per-account credentials for every engine. v1 shows the footer row disabled with "coming soon".
- Providers mahcode has no quota source for (e.g. IDE subscriptions): not shown.
- Cost in money / token counts — this panel is about limits, not spend.
