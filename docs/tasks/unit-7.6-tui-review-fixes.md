# Unit 7.6 Task: Address rust-reviewer Audit Findings for Phase 7 Sign-Off

## Objective
Surgically resolve all findings from the `rust-reviewer` audit across `crates/mahcode-tui`:

1. **`crates/mahcode-tui/src/markdown.rs` (HIGH & MEDIUM):**
   - Line 396: Replace byte-chunking and `.expect("ASCII chunks are valid UTF-8")` with char-boundary / UTF-8 aware slicing (e.g. iterating over `chars()` and accumulating up to `avail` width, or using `from_utf8_lossy`).
   - Line 144: Replace `.expect("peeked event is still available")` with safe `if let Some(event) = events.next()`.
   - Lines 257-258 & 264-265: Replace `.unwrap() else { unreachable!(...) }` with clean pattern matching `if let Some(Event::Text(text)) = events.next()` and `if let Some(Event::Code(code)) = events.next()`.

2. **`crates/mahcode-tui/src/widgets/input.rs` (MEDIUM):**
   - Lines 80 & 95: In `backspace()` and `delete()`, replace `.unwrap()` with `if let Some(c) = self.buffer[..self.cursor].chars().next_back()` and `if let Some(c) = self.buffer[self.cursor..].chars().next()`.

3. **`crates/mahcode-tui/src/app.rs` (MEDIUM & LOW):**
   - Lines 148-158: In `handle_key_event` on double-ESC (`Armed -> Aborted`), actually dispatch cancellation:
     ```rust
     if let Some(session_id) = self.active_session_id {
         let _ = ws_sender.send_command(crate::client::WsCommand::Cancel { session_id });
     }
     ```
   - Line 350: Replace `unreachable!()` in side-drawer title matching with a safe fallback `"—"`.

4. **`crates/mahcode-tui/src/terminal.rs` (LOW):**
   - In `TerminalGuard::new()`, if `execute!(stdout, EnterAlternateScreen, EnableMouseCapture)` fails after `terminal::enable_raw_mode()` succeeds, ensure `terminal::disable_raw_mode()` is called before returning the error.

## Verification
- `cargo check --workspace`
- `cargo test --workspace`
- `cargo clippy --workspace --all-targets -- -D warnings`
- Line count check (all files <= 1,000 lines)
