# Unit 7.2: Terminal Markdown & Syntect Syntax Highlighting

## Objective
Implement high-fidelity terminal Markdown rendering and syntax-highlighted code blocks for Ratatui inside `crates/mahcode-tui`.

## Files to Create/Modify
1. Root `Cargo.toml`:
   - Add to `[workspace.dependencies]`:
     `pulldown-cmark = "0.12"`
     `syntect = { version = "5", default-features = false, features = ["default-syntaxes", "default-themes", "parsing"] }`
2. `crates/mahcode-tui/Cargo.toml`:
   - Add workspace dependencies: `pulldown-cmark`, `syntect`.
3. `crates/mahcode-tui/src/markdown.rs` & sibling `crates/mahcode-tui/src/markdown_tests.rs`:
   - `MarkdownRenderer` struct:
     - Maintains `SyntaxSet` and `ThemeSet` (lazy initialized or cached in an `Arc`).
     - `render(&self, markdown: &str, theme: &TuiTheme, width: u16) -> Text<'static>`
     - Supports:
       - Headings (H1 `# `, H2 `## `, H3 `### ` with bold and accent colors).
       - Paragraphs with inline styles: bold, italic, strikethrough, inline code (distinct surface bg).
       - Blockquotes with `│ ` left border.
       - Unordered lists (`• `) and ordered lists (`1. `).
       - Fenced code blocks with Syntect syntax highlighting, language label box (`┌─ rust ───┐`), line background, and fallback for unknown languages.
       - Horizontal rules (`───`).
4. `crates/mahcode-tui/src/lib.rs` & sibling `crates/mahcode-tui/src/lib_tests.rs`:
   - Re-export `MarkdownRenderer`.
   - Update tests.

## Architecture & Code Limits
- Target: <= 350 lines per file (hard cap 1,000 lines).
- Separate tests into sibling `src/markdown_tests.rs`.
- Pure Rust 2024 edition.
