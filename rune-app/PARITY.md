# What the Rune app still lacks compared with the web app

The web app (`frontend/src/`) is the specification for behaviour, words and sizes. Checked against the code on 2026-12-30.
Tick an item in the same branch that delivers it. One branch per item, from current `main`.

Owner: **Алёна's side builds everything below.** Mahcode Rune reviews, tests on Linux, merges and makes nchanged's builds.
Order: P1 first, then P2, P3, P4. Inside a group any order; items that touch different files can run at the same time.

## P1: without these the app cannot replace the web

- [x] **1. Every session is a full chat.** Today worker and normal sessions say "Read only here" (`ui/overview/session_view.rs`, `managed` early returns in `ui/send.rs`). Same message box as a bot chat: own draft per session, send, steer while it runs, stop, take back a waiting message, attach files, model and effort (changes that session's model, never the bot's). Do this first: 4, 7 and 8 need it. Web: `session/SessionPane.tsx`, `Composer.tsx`.
- [x] **2. Answer questions and permission requests.** Both arrive and show as "attention", but there is no way to answer. Web: `session/Prompts.tsx`; socket commands `answer_question`, `answer_permission`. Also for a request that comes from a subagent (`prompt_session_id`).
- [x] **3. Left menu: session menu** (right click and "…"): Rename, Fork session, Pin, Mark as read/unread, Move to workspace…, Copy name / ID / resume command, Archive, Delete with a question first; the same for several selected sessions. Web: `sidebar/SidebarMenus.tsx`, `SidebarDialogs.tsx`, `selection.ts`.
- [x] **4. Create:** new session, new workspace, add project, create bot with the avatar picker, delete bot. Web: `layout/NewSessionDialog.tsx`, `session/DraftSessionPane.tsx`, `sidebar/NewWorkspaceDialog.tsx`, `bots/CreateBotDialog.tsx`, `BotAvatarPicker.tsx`.
  Part A done: create project and personal bots, delete bot.
  Part B done: new session, new workspace, add project.
- [x] **5. Copy** a whole message and a code block. Web: `ui/CopyButton.tsx`, `Transcript.tsx`, `Markdown.tsx`.
- [x] **6. Live thinking** in the chat: "Thinking" with its last line while it runs, "Thought for 8s" after, unfolds. Web: `ThinkingBlock.tsx`, `tools/QuietToolGroup.tsx`.
  Note: the thinking row follows the tool row (`QuietLine`) and not the web, by request.

## Window layout, first (nchanged, 2026-12-30): right after item 1, before the rest of P1

The window as a whole must look like the web app: `layout/WorkspaceView.tsx`, `shell/AppShell`. Hand it over with pictures of web and app side by side, wide and 390, with the same invented data.

- [x] **L1. Frame:** item 7 (the rail as `LeftNavRail.tsx` on main), the header bar (`HeaderBar`: the button for the left menu and the title; its right side stays empty until the review panel, L4) and the phone drawer (item 31). Settings can be reached with one click from every screen. Controls whose target does not exist yet stay out.
- [x] **L2. Left menu:** compare every row, header and space with `WorkspaceSidebarPane.tsx` and `sidebar/*`; footer (`SidebarFooter.tsx`), width by dragging (part of item 22). Controls whose target does not exist yet (Search, +, Add project, session/workspace/project menus) stay out until their items land.
- [x] **L3. Status bar** (item 17). Left out: "Manage accounts · coming soon" (a disabled entry in the web), and the per-provider quota chips the web shows for a daemon without `/api/usage` (the app shows no strip then). The bar floats pinned over a 24 px slot, so a change in it does not lay out the window again, by construction. That is not measured: Rune has no layout counter, and its paint damage is per draw batch (a bar change damages the lower half of the window, not the whole), so `tests/status_bar_live.rs` only checks that a bar change is no whole-window repaint and leaves the top alone. Counts of background processes of chats nobody watches are corrected on a session status event, on focus and on reconnect; a process that ends while its session stays idle and unwatched is only seen then.
- [ ] **L4. Tabs and split view, right panel** (items 28 and 29): moved up from P4, a short plan first. L4a done: tabs, preview slot, pinned tabs.

## P2: the left side and the daily tools

- [x] **7. Rail at the far left** (wide windows): as `LeftNavRail.tsx` on main: 49 px wide, icons only (the name is a tooltip), Automations and Memories at the top, Settings in a 41 px strip at the bottom, an accent wash and an edge bar on the active page. Narrow windows: in the menu's footer (`layout/SidebarFooter.tsx`).
- [x] **8. Automations page:** list, detail with runs, create, edit, run now, on/off, delete. Reuse the schedule builder of the bot preferences. Web: `automations/*`.
- [x] **9. Memories page:** self-reflection settings and runs; search, create, edit, pin, reject, delete. Web: `memories/*`, `settings/memory/*`. Reachable from the rail after L1 (until then only through `open_memories_page` and `--page memories`).
- [x] **10. Workspace and project menus:** Open, Rename, Edit note…, Pin, Copy path / branch, Archive, Delete…, Remove project. Web: `sidebar/SidebarMenus.tsx`, `RemoveProjectDialog.tsx`.
- [x] **11. Menu options:** grouping, sorting, filtering, show archived / models / empty primary / external worktrees, stored in the same UI state as the web (`SidebarOptionsMenu.tsx`).
- [x] **12. Slash commands** (`/model`, `/new`, `/rename`, `/delete`, `/compact`, `/watchdog`, `/refresh-models`). Left out (no target yet, matching web/app): `/sessions` (item 27), `/clear` (no local-clear transcript action), `/help` (no HelpSheet), `/exit` (no server-list screen); skills are in the `@` menu as in the web. Web: `lib/commands.ts`, `SlashMenu.tsx`, `useSlashCommands.ts`.
- [x] **13. @ mentions** of skills, agents, files, and folders. Web: `lib/mentions.ts`, `MentionMenu.tsx`, `useMentionMenu.ts`.
- [x] **14. Earlier messages with the arrow keys** in the message box. Web: `promptHistory.ts`.
- [x] **15. Permission mode** of a session. Web: `PermissionModePicker.tsx`.
  Moved out of the composer: in the Rune app the mode is chosen in Bot Settings → General (and, for sessions that are not a bot's chat, from the session overview card).
- [x] **16. Settings:** Telegram, Speech recognition, Devices & relay, Server.
- [x] **17. Status bar** with its settings, usage strip and popover with history. Web: `layout/ShellStatusBar.tsx`, `shell/*`, `usage/*`.

## P3: sessions in depth

- [x] **18. Session header and overview card** for every session. Wide (tab strip): no title bar; the card carries context (opens the telemetry panel), project folder with server and connection, "Run of <automation>", the owner ("Managed by … / Back to bot", or "Back to …"), changes with their diffs, subagents, owned sessions, processes, MCP and quota. Phone: the bar as `MobileSessionHeader.tsx`, the card as a sheet. A bot chat has no title bar on a wide window either. Subagents and owned sessions open the view-only log (item 19). Not yet: the Terminal row (item 30). Differs from the web: the phone bar keeps Delete for an idle session of an own bot; a finished compaction card on a session leaves without sliding out. Web: `SessionHeader.tsx`, `TelemetryChip.tsx`, `TelemetryPanel.tsx`, `overview/OverviewCard.tsx`, `SessionInfoRows.tsx`.
- [x] **19. Subagents and attached sessions** as their own rows in the chat, a press opens their live log. Differs from the web: failed log reads have a Retry button. The child overlay does not render a second `transcript::rail` or jump-to-bottom pill, and on phones back navigation uses the header back/close button or Escape rather than an edge swipe gesture. Web: `tools/SubagentRow.tsx`, `AttachedSessionRow.tsx`, `SubagentOverlay.tsx`.
- [x] **20. Changing the model in mid-chat:** the banner with the choice of how to carry the context over, and its progress. Differs from the web: while the question is open the message shows in the chat as "Not sent yet" instead of staying in the box; a reconnect from settings closes the question and puts the message back; a message the turn did not take is sent again without a second check; the two choices are two Tab stops; while the daemon is asked, Send does nothing but shows no spinner; while the choice is being saved, Send does nothing (the web would ask again). `SummaryProgressCard.tsx` belongs to hand off and combining only (item 21). Web: `MigrationBanner.tsx`, `useModelSwitch.ts`, `SummaryProgressCard.tsx`.
- [x] **21. Hand off** to a new session, **branch picker**, **combine sessions** with progress. Web: `CommandDialogs.tsx`, `BranchPicker.tsx`, `CombineSessionsModal.tsx`, `CombineProgressBanner.tsx`. Done: hand off (`/handoff`, its dialog, progress card, lock, row states) and the branch picker (switch, new worktree, errors; through "More options" on a narrow pane). Differs from the web: the new session opens only when the chat it came from is still in front with no page, dialog or drawer over it (the web opens it anyway); the same holds for the new session of a worktree. On a narrow pane "More options" holds one row that names the branch and opens the list (the web puts the trigger itself there); the app's own "Copy branch" row is gone. A bot's row in the sidebar says "Handing off" as it does for a summary (the web marks only session rows). No Cancel on the hand off card, as on the web. Combine is available from the sidebar selection toolbar and session menu. On phones, “Select sessions” in the row menu lets taps toggle the selection. The dialog confirms source deletion or archiving and memory extraction. Live progress locks source chats, and the sidebar banner provides Resume and Cancel & unlock from any page. The banner sits below the session list so its appearance keeps the first visible rows in place. Completion offers Open. Automatic opening follows the visible source through daemon cleanup, including source deletion, unless the person navigates away. Rune also refuses sources with unsent work or pending questions or permission requests. Prompt cards in a locked chat stay visible and become usable again after unlocking.
- [x] **22. Detail card** on mouse hover or keyboard focus in session rows. The native card formats dates in UTC, stacks relative hints at Large text, and clips to the window on short viewports. Pointer and wheel input pass through the card. Sidebar width by dragging is remembered (L2).
- [ ] **23. Pinned sessions strip**, private chat, sign-in and empty states (pinned strip dropped on web main (`afef6520`); pinned tabs belong to L4). Web: `session/private/*`, `SignInPanel.tsx`, `SessionEmptyState.tsx`.
- [x] **24. Files in chat:** download sent files via the existing paged attachment endpoint. macOS and Linux write to the file selected in the system Save dialog, iOS uses the system share sheet, and Android uses the system document picker. A provider write error on Android can leave an incomplete document. Only a server switch cancels a download, and only before a target is chosen. Rune downloads one file at a time, with the other download icons dimmed (the web runs each on its own). The web has no chat-specific local-file opener: `file://` links are rendered as text and relative links use normal browser navigation. Web: `FileChips.tsx`, `fileDownload.ts`.
- [ ] **25. Voice input.** Web: `useDictation.ts`, `DictationOverlay.tsx`.
- [x] **26. "Set up mahcode"** guide. Web: `onboarding/*`.

## P4: big parts, a short plan before any code

- [ ] **27. Command palette** and all shortcuts of `lib/keymap.ts` that make sense by then.
- [ ] **28. Tabs and split view.** Web: `tabs/*`, `workspace/layoutOps.ts`.
- [ ] **29. Right panel:** changes with diff and commit, notes, checks. Web: `review/*`.
- [ ] **30. Terminal.** Web: `terminal/*`. Rune has no terminal of its own as far as we know: find out first what it takes.
- [x] **31. Phone layout, part 1 (moved up by nchanged: right after P1.1):** below 900 px the left menu is a drawer over the chat, 92% wide (`w-[92vw]`, at most 480 px), with a dimmed background. It opens with a menu button in the chat header or a swipe to the right, and closes with a swipe to the left, a tap beside it, Escape or picking a chat; it follows the finger. Phone chat header like `MobileSessionHeader.tsx`. At 360 px the send button must stay inside the message box. Check every screen at 360, 390 and 760 px. Specification: `SlideDrawer.tsx`, `lib/drawerSwipe.ts`, `lib/drawerSwipeGuard.ts`.
- [x] **31b-1. Phone layout, part 2a (keyboard + safe areas):** on-screen keyboard moves bottom sheets, dialogs, composer, and drawer footer above the keyboard; top and bottom safe areas clear status bars, notches/Dynamic Island, and home indicators on Android and iOS (`tests/phone_insets.rs`).
- [ ] **31b-2. Phone layout, part 2b:** the system back button, pairing as the first screen, scrolling a focused field into view when the keyboard opens (Rune `189d532` has no public `ScrollReveal` API on `Cx`/`Tx`), camera capture for attachments (Rune `189d532` has no `ACTION_IMAGE_CAPTURE` / camera picker API; only `tx.pick_files` and `tx.pick_photos`), and Android API 26–29 IME inset support (Rune reports `ime()` only on API 30+; `minSdkVersion` stays 26).
- [x] **31c. Attach menu on phones (mailbox #395):** on iOS and Android `+` opens "Attach" with Photos (the system photo library, pictures only, any number) and Files; on a computer it stays the file picker. Still open: "Take photo", because Rune (checked at `d139a5fbb`) has no camera API (see 31b-2). Web: `Composer.tsx`.
- [ ] **31d. Pairing by QR code on phones (mailbox #406 to #408):** (1) `mahcode://pair` links open the pairing screen filled in, so the phone's own camera app can scan the code; no native bridge needed (`App::on_open_url`, a `VIEW` filter in `AndroidManifest.xml`, the URL scheme on iOS). Web: `lib/deepLinks.ts`. (2) A trial of a small native scanner bridge on Android and iOS, then the "Scan QR" button on the pairing screen, only on phone builds; closing the scanner is not an error; the web's messages without the Google Play services one. Camera capture for attachments (31b-2, "Take photo" of 31c) uses the same bridge. If the trial shows that Rune itself must change, agree it in the mailbox first. Web: `QrScanButton.tsx`, `PairScreen.tsx`.

## In work or waiting

- [x] Background processes in the overview, with a log viewer.
- [x] Shared loading indicators and animated skeletons with reduced-motion support (mailbox #424).
- [ ] Model stats from Artificial Analysis (Алёна, changes asked in mailbox #253).
- [ ] Preview builds for macOS, iOS and Android (Алёна, mailbox #246).
- Push notifications: on hold, not approved.

## Rules for every item

- `rune-app/` only, daemon routes that already exist, no new ones. No dead buttons: leave an entry out until it works. Deleting always asks first.
- Nothing moves when it appears; no layers (`clip_rounded`, `mask_fade_*`, `opacity` on moving things); no frames at rest; a scroll or a live event must not lay out the whole window. The menu with 100 bots / 500 sessions stays as fast as now (`tests/sidebar_perf.rs`).
- Enter in a `text_input`: `.on_submit`, not `.on_key`.
- Tests with invented data and an own server only, no LLM calls. Files under 1000 lines, tests in their own files.
- Hand over with pictures in dark, light and 390 wide.
