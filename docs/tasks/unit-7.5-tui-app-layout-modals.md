# Unit 7.5: Split Panes, Subagent & Overseer Inspection Drawers & Centered Modals

## Objective
Implement the complete full-screen terminal application loop, split layouts, inspection drawers, command modals, and double-ESC abort workflow inside `crates/mahcode-tui`.

## Files to Create/Modify
1. `crates/mahcode-tui/src/layout.rs` & sibling `crates/mahcode-tui/src/layout_tests.rs`:
   - Layout calculation functions for Ratatui:
     - Header area (connection status chip `● Connected`/`Disconnected`, active model tag, overseer status pill).
     - Central viewport: Main transcript area + optional right-hand side drawer (30% width) for Telemetry, Subagent inspection (strictly view-only), or Overseer run timeline.
     - Bottom area: Input widget + keybinding status line.
     - Modal popup layout helper calculating centered rectangular chunks with min/max bounds.
2. `crates/mahcode-tui/src/modals.rs` & sibling `crates/mahcode-tui/src/modals_tests.rs`:
   - `TuiModal` enum:
     - `Help`: Keybindings cheatsheet and slash commands.
     - `ModelPicker`: Searchable list of models/providers.
     - `Sessions`: Searchable sessions list with project tags and selection.
     - `Overseer`: Recipe toggles (watcher, onstop, compact).
     - `Question`: Interactive single/multi-choice selection with write-in buffer.
   - `ModalWidget`: Renders the active modal over a centered floating block with `Clear` backdrop.
3. `crates/mahcode-tui/src/app.rs` & sibling `crates/mahcode-tui/src/app_tests.rs`:
   - `SidePanelMode`: `None`, `Telemetry`, `Subagent(usize)`, `Overseer(Option<usize>)`.
   - `AbortState`: Idle, Armed (1st ESC: `Press ESC again to abort`), Aborted.
   - `App` struct coordinating state:
     - `theme: TuiTheme`
     - `transcript: TranscriptState`
     - `input: InputState`
     - `side_panel: SidePanelMode`
     - `active_modal: Option<TuiModal>`
     - `abort_state: AbortState`
     - `connected: bool`
     - `subagents: Vec<SubagentInfo>`
     - `overseer_runs: Vec<OverseerRunInfo>`
     - `handle_key_event(&mut self, key: KeyEvent, ws_sender: &TuiWsSender)`
     - `handle_server_message(&mut self, msg: WsServerMessage)`
     - `render(&self, frame: &mut Frame)`
4. `crates/mahcode-tui/src/lib.rs` & sibling `crates/mahcode-tui/src/lib_tests.rs`:
   - Re-export `App`, `TuiModal`, `SidePanelMode`, `AbortState`, `layout`.
   - Update tests.

## Architecture & Code Limits
- Target: <= 400 lines per file (hard cap 1,000 lines).
- Tests strictly in sibling `*_tests.rs` files.
- Pure Rust 2024 edition.
