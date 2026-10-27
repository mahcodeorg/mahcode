# Unit 7.4: Interactive TUI Widgets — Thinking Accordion, Tool Cards, Transcript Stream & Input

## Objective
Author the core interactive TUI widgets for Ratatui inside `crates/mahcode-tui/src/widgets/`, replicating OpenCode's polished terminal interface:
1. `ThinkingWidget`: Collapsible CoT drawer with live braille spinner (`⠋⠙⠹...`), elapsed seconds timer, completed summary (`Thought for Xs`), and expandable markdown content.
2. `ToolCardWidget`: Inline tool cards displaying shell execution (`$ <command>` with exit status chip and collapsible stdout/stderr), read/write previews, and unified diff syntax highlighting (`-` red / `+` green).
3. `TranscriptWidget`: Auto-scrolling chat viewport integrating Markdown messages, inline Thinking accordions, inline Tool cards, and amber Overseer poke banners with keyboard scroll controls.
4. `InputWidget`: Interactive command & message input bar with cursor editing, command history, and slash command detection.

## Files to Create/Modify
1. `crates/mahcode-tui/src/widgets/mod.rs`:
   - Re-exports of all widgets.
2. `crates/mahcode-tui/src/widgets/thinking.rs` & `crates/mahcode-tui/src/widgets/thinking_tests.rs`:
   - `ThinkingState`: `thinking: String`, `is_active: bool`, `start_time: Instant`, `duration: Option<Duration>`, `is_expanded: bool`.
   - `ThinkingWidget`: Renders header bar with spinner/timer and expandable drawer.
3. `crates/mahcode-tui/src/widgets/tool_card.rs` & `crates/mahcode-tui/src/widgets/tool_card_tests.rs`:
   - `ToolCardState`: `tool_name: String`, `arguments: Value`, `output: Option<String>`, `is_error: bool`, `is_expanded: bool`.
   - `ToolCardWidget`: Renders distinct stylized cards for bash/shell commands, file reads/writes, edits/patches, and subagent spawns.
4. `crates/mahcode-tui/src/widgets/transcript.rs` & `crates/mahcode-tui/src/widgets/transcript_tests.rs`:
   - `TranscriptItem`: `User(String)`, `Assistant { content: String, thinking: Option<ThinkingState>, tools: Vec<ToolCardState> }`, `OverseerPoke { recipe: String, action: String, content: String }`.
   - `TranscriptState`: scroll offset, max scroll, auto-scroll to bottom behavior.
   - `TranscriptWidget`: Renders full viewport using `MarkdownRenderer` and `TuiTheme`.
5. `crates/mahcode-tui/src/widgets/input.rs` & `crates/mahcode-tui/src/widgets/input_tests.rs`:
   - `InputState`: text buffer, cursor position, history index, command history.
   - `InputWidget`: Renders prompt `> ` with cyan border, cursor, and placeholder.
6. `crates/mahcode-tui/src/lib.rs` & `crates/mahcode-tui/src/lib_tests.rs`:
   - Re-export `widgets` and its public types.

## Architecture & Code Limits
- Target: <= 350 lines per file (hard cap 1,000 lines).
- Tests strictly in sibling `*_tests.rs` files.
- Pure Rust 2024 edition.
