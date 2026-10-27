# Unit 7.1: mahcode-tui Crate Setup, Terminal Event Loop & Dark Theme

## Objective
Establish `crates/mahcode-tui` as the 6th focused crate in the `mahcode` workspace, providing:
1. Terminal event loop with Crossterm event polling (keys, mouse, resize, tick) and clean shutdown.
2. RAII `TerminalGuard` entering raw mode, alternate screen, and ensuring cleanup on Drop or error.
3. OpenCode-inspired terminal dark theme (`TuiTheme`) with semantic palette and Style helpers.
4. Clean crate exports and comprehensive sibling unit tests.

## Files to Create/Modify
1. Root `Cargo.toml`:
   - Add `"crates/mahcode-tui"` to `members` and `default-members`.
   - Add `ratatui = "0.30"` and `crossterm = { version = "0.29", features = ["event-stream"] }` to `[workspace.dependencies]`.
2. `crates/mahcode-tui/Cargo.toml`:
   - Package metadata (edition 2024, rust-version 1.85, name "mahcode-tui").
   - Dependencies: `mahcode-core`, `ratatui`, `crossterm`, `tokio`, `thiserror`, `tracing`, `serde`, `serde_json`, `futures-util`.
3. `crates/mahcode-tui/src/error.rs`:
   - `TuiError` enum with `Io`, `Crossterm`, `Channel`, etc.
4. `crates/mahcode-tui/src/theme.rs` & sibling `crates/mahcode-tui/src/theme_tests.rs`:
   - `TuiTheme` struct with:
     - `bg` (#0a0a0a, `Color::Rgb(10, 10, 10)`)
     - `surface` (#121212, `Color::Rgb(18, 18, 18)`)
     - `border` (#27272a, `Color::Rgb(39, 39, 42)`)
     - `border_active` (#22d3ee, `Color::Rgb(34, 211, 238)`)
     - `text_primary` (#e7e5e4, `Color::Rgb(231, 229, 228)`)
     - `text_muted` (#a1a1aa, `Color::Rgb(161, 161, 170)`)
     - `accent` (#22d3ee)
     - `success` (#34d399)
     - `warning` (#fbbf24)
     - `danger` (#f87171)
     - Pre-configured methods for `block_style`, `active_block_style`, `badge_style`, `code_style`, `diff_added_style`, `diff_removed_style`.
5. `crates/mahcode-tui/src/event.rs` & sibling `crates/mahcode-tui/src/event_tests.rs`:
   - `TuiEvent` enum: `Key(KeyEvent)`, `Mouse(MouseEvent)`, `Resize(u16, u16)`, `Tick`.
   - `EventHandler` with `new(tick_rate: Duration)`, `next().await -> Result<TuiEvent>`, background tokio task selecting on `crossterm::event::EventStream` and `tokio::time::interval`, with cancellation on Drop.
6. `crates/mahcode-tui/src/terminal.rs` & sibling `crates/mahcode-tui/src/terminal_tests.rs`:
   - `TerminalGuard` providing RAII raw mode enter/exit, alternate screen enter/leave.
7. `crates/mahcode-tui/src/lib.rs` & sibling `crates/mahcode-tui/src/lib_tests.rs`:
   - Public re-exports: `TuiTheme`, `TuiEvent`, `EventHandler`, `TerminalGuard`, `TuiError`.

## Architecture & Code Limits
- Target: <= 300 lines per file (hard cap 1,000 lines).
- Tests strictly in sibling `*_tests.rs` files.
- Pure Rust 2024 edition.
