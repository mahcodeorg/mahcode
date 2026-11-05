//! Unit tests for the terminal Markdown renderer.
//!
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `markdown.rs`.

use super::*;

use ratatui::style::{Color, Modifier, Style};

/// Renders `markdown` with the dark theme at 80 columns.
fn render(markdown: &str) -> Text<'static> {
    let renderer = MarkdownRenderer::new();
    let theme = TuiTheme::dark();
    renderer.render(markdown, &theme, 80)
}

fn render_at_width(markdown: &str, width: u16) -> Text<'static> {
    MarkdownRenderer::new().render(markdown, &TuiTheme::dark(), width)
}

/// Concatenates the text content of every span in a line.
fn line_text(line: &Line) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

/// A blank line carries no visible text (no spans, or only empty spans).
fn is_blank(line: &Line) -> bool {
    line.spans.is_empty() || line.spans.iter().all(|span| span.content.is_empty())
}

/// Blank line indices in the rendered output.
fn blank_lines(text: &Text) -> Vec<usize> {
    text.lines
        .iter()
        .enumerate()
        .filter(|(_, line)| is_blank(line))
        .map(|(index, _)| index)
        .collect()
}

/// The base style used for ordinary paragraph text.
fn base_style(theme: &TuiTheme) -> Style {
    Style::default().fg(theme.text_primary).bg(theme.bg)
}

#[test]
fn empty_markdown_produces_no_lines() {
    let text = render("");
    assert!(text.lines.is_empty());

    let text = render("   ");
    assert!(text.lines.is_empty());
}

#[test]
fn plain_paragraph_uses_theme_primary_style() {
    let text = render("Hello world");
    assert_eq!(text.lines.len(), 1);
    assert_eq!(line_text(&text.lines[0]), "Hello world");
    let theme = TuiTheme::dark();
    assert_eq!(
        text.lines[0].spans[0].style,
        base_style(&theme),
        "plain text uses text_primary on bg"
    );
}

#[test]
fn paragraphs_are_separated_by_blank_lines() {
    let text = render("one\n\ntwo");
    assert_eq!(text.lines.len(), 3);
    assert_eq!(line_text(&text.lines[0]), "one");
    assert!(text.lines[1].spans.is_empty(), "blank separator line");
    assert_eq!(line_text(&text.lines[2]), "two");
}

#[test]
fn wrapped_paragraph_has_no_blank_lines_between_wrapped_lines() {
    let renderer = MarkdownRenderer::new();
    let theme = TuiTheme::dark();
    let text = renderer.render(
        "aaa bbb ccc ddd eee fff ggg hhh iii jjj kkk lll",
        &theme,
        24,
    );
    assert!(
        text.lines.len() > 1,
        "paragraph should wrap: {:?}",
        text.lines
    );
    // Lines wrapped within the same paragraph flow tight: zero blank lines
    // between them.
    assert!(
        text.lines.iter().all(|line| {
            !line.spans.is_empty() && line.spans.iter().any(|span| !span.content.is_empty())
        }),
        "wrapped paragraph lines must stay tight: {:?}",
        text.lines
    );
}

#[test]
fn single_blank_line_between_paragraph_and_heading() {
    let text = render("a short paragraph\n\n# Heading");
    assert_eq!(blank_lines(&text), vec![1], "one blank between blocks");
    assert_eq!(line_text(&text.lines[0]), "a short paragraph");
    assert_eq!(line_text(&text.lines[2]), "Heading");
}

#[test]
fn single_blank_line_between_paragraph_and_code_block() {
    let text = render("a short paragraph\n\n```text\ncode\n```");
    assert_eq!(blank_lines(&text), vec![1], "one blank between blocks");
    assert_eq!(line_text(&text.lines[0]), "a short paragraph");
    assert!(
        line_text(&text.lines[2]).starts_with("▎ text"),
        "code block follows the single blank line"
    );
}

#[test]
fn single_blank_line_between_two_headings() {
    let text = render("# First\n\n## Second");
    assert_eq!(blank_lines(&text), vec![1], "one blank between blocks");
    assert_eq!(line_text(&text.lines[0]), "First");
    assert_eq!(line_text(&text.lines[2]), "Second");
}

#[test]
fn headings_render_as_bold_text_without_hash_markers() {
    let theme = TuiTheme::dark();
    let expected_body = base_style(&theme).add_modifier(Modifier::BOLD);

    for (marker, body) in [
        ("# ", "Title one"),
        ("## ", "Title two"),
        ("### ", "Title three"),
    ] {
        let text = render(&format!("{marker}{body}"));
        assert_eq!(text.lines.len(), 1, "{marker}heading is a single line");
        let line = &text.lines[0];
        assert_eq!(line_text(line), body);
        assert!(!line_text(line).contains('#'));
        assert_eq!(
            line.spans[0].style, expected_body,
            "{marker}body is bold primary text"
        );
    }

    // Deeper headings also convert cleanly to bold text without `#`.
    let text = render("#### Deep");
    assert_eq!(line_text(&text.lines[0]), "Deep");
}

#[test]
fn inline_styles_are_applied_to_segments() {
    let text = render("**bold** *italic* ~~strike~~ `code`");
    assert_eq!(text.lines.len(), 1);
    let line = &text.lines[0];
    let contents: Vec<String> = line.spans.iter().map(|s| s.content.to_string()).collect();
    assert!(
        contents.iter().any(|c| c.trim() == "bold"),
        "bold segment present: {contents:?}"
    );
    assert!(
        contents.iter().any(|c| c.trim() == "italic"),
        "italic segment present: {contents:?}"
    );
    assert!(
        contents.iter().any(|c| c.trim() == "strike"),
        "strikethrough segment present: {contents:?}"
    );
    assert!(
        contents.iter().any(|c| c.trim() == "code"),
        "inline code segment present: {contents:?}"
    );

    let theme = TuiTheme::dark();
    let base = base_style(&theme);
    let style_of = |word: &str| {
        line.spans
            .iter()
            .find(|span| span.content.trim() == word)
            .map(|span| span.style)
            .unwrap_or_else(|| panic!("segment {word:?} not found in {contents:?}"))
    };
    assert_eq!(style_of("bold"), base.add_modifier(Modifier::BOLD));
    assert_eq!(style_of("italic"), base.add_modifier(Modifier::ITALIC));
    assert_eq!(style_of("strike"), base.add_modifier(Modifier::CROSSED_OUT));
    assert_eq!(
        style_of("code"),
        Style::default().bg(theme.surface).fg(theme.success),
        "inline code uses a distinct surface background"
    );
}

#[test]
fn blockquote_renders_vertical_border_prefix() {
    let text = render("> quoted text");
    assert_eq!(text.lines.len(), 1);
    let line = &text.lines[0];
    assert_eq!(line_text(line), "│ quoted text");
    assert_eq!(line.spans[0].content, "│ ");
    assert_eq!(
        line.spans[0].style.fg,
        Some(TuiTheme::dark().text_muted),
        "blockquote border is muted"
    );

    let text = render("> > nested quote");
    assert_eq!(line_text(&text.lines[0]), "│ │ nested quote");
}

#[test]
fn unordered_list_renders_orange_hyphen_markers() {
    let text = render("- apples\n- bananas");
    assert_eq!(text.lines.len(), 2);
    assert_eq!(line_text(&text.lines[0]), "- apples");
    assert_eq!(line_text(&text.lines[1]), "- bananas");
    assert_eq!(
        text.lines[0].spans[0].content, "- ",
        "hyphen marker is present"
    );
    assert_eq!(
        text.lines[0].spans[0].style.fg,
        Some(Color::Rgb(249, 115, 22))
    );
}

#[test]
fn ordered_list_renders_numbers() {
    let text = render("1. first\n2. second");
    assert_eq!(text.lines.len(), 2);
    assert_eq!(line_text(&text.lines[0]), "1. first");
    assert_eq!(line_text(&text.lines[1]), "2. second");

    // A list can start at a custom number.
    let text = render("5. fifth\n6. sixth");
    assert_eq!(line_text(&text.lines[0]), "5. fifth");
    assert_eq!(line_text(&text.lines[1]), "6. sixth");
}

#[test]
fn list_item_marker_replaces_continuation_indent() {
    // Nested list: the inner item's marker replaces its frame's indent on the
    // first line, outer frames keep indenting continuation lines.
    let text = render("- outer item\n  - inner item");
    assert_eq!(text.lines.len(), 2);
    assert_eq!(line_text(&text.lines[0]), "- outer item");
    assert_eq!(line_text(&text.lines[1]), "  - inner item");

    // Blockquote prefix stacks on top of list prefixes.
    let text = render("> - item one");
    assert_eq!(line_text(&text.lines[0]), "│ - item one");
}

#[test]
fn fenced_code_block_has_subtle_label_and_accent_without_box() {
    let text = render("```rust\nfn main() {\n    println!(\"hi\");\n}\n```");
    assert!(
        text.lines.len() >= 4,
        "code block includes a label and content lines: {:?}",
        text.lines
    );

    let label = line_text(&text.lines[0]);
    assert!(
        label.starts_with("▎ rust"),
        "accent line labels the language: {label}"
    );

    // The slim accent stays on each line, with no right or bottom frame.
    for line in &text.lines[1..] {
        let content = line_text(line);
        assert!(
            content.starts_with("▎ "),
            "content line starts with accent: {content}"
        );
        assert!(
            !content.contains('┌')
                && !content.contains('┐')
                && !content.contains('└')
                && !content.contains('┘'),
            "code block has no rectangular frame: {content}"
        );
    }

    // The code body is syntax highlighted: at least one code token differs from
    // the theme's primary text color (keywords are colored by Syntect).
    let theme = TuiTheme::dark();
    let tokens: Vec<&Span> = text.lines[1..text.lines.len() - 1]
        .iter()
        .flat_map(|line| line.spans.iter())
        .filter(|span| {
            let content = span.content.as_ref();
            !content.trim().is_empty() && content != CODE_MARKER
        })
        .collect();
    assert!(!tokens.is_empty(), "code tokens were rendered");
    assert!(
        tokens
            .iter()
            .any(|span| span.style.fg != Some(theme.text_primary)),
        "fenced code blocks are syntax highlighted"
    );
    assert!(
        tokens
            .iter()
            .all(|span| span.style.bg != Some(theme.surface)),
        "code spans avoid the bright surface fill"
    );
}

#[test]
fn unknown_language_falls_back_gracefully() {
    let text = render("```totally-unknown-language\nlet x = 1;\n```");
    assert!(!text.lines.is_empty());
    let top = line_text(&text.lines[0]);
    assert!(
        top.starts_with("▎ totally-unknown-language"),
        "label survives: {top}"
    );

    // No language at all falls back to "text".
    let text = render("```\nplain code\n```");
    let top = line_text(&text.lines[0]);
    assert!(
        top.starts_with("▎ text"),
        "unnamed block is labelled text: {top}"
    );
}

#[test]
fn horizontal_rule_renders_filler_line() {
    for marker in ["---", "***", "___"] {
        let text = render(marker);
        assert_eq!(text.lines.len(), 1, "{marker} produces a single rule line");
        let line = line_text(&text.lines[0]);
        assert_eq!(line, "─".repeat(80), "{marker} fills the width: {line}");
    }
}

#[test]
fn markdown_table_renders_aligned_columns() {
    let text =
        render("| Entry | Type |\n|-------|-------|\n| foo   | bar   |\n| longentry | baz |");
    let lines: Vec<String> = text.lines.iter().map(line_text).collect();
    assert_eq!(text.lines.len(), 6);
    let line_width = |line: &Line| line.width();

    // Top border (`┌───┬───┐`).
    assert!(lines[0].starts_with('┌') && lines[0].ends_with('┐'));
    assert_eq!(lines[0].matches('┬').count(), 1);

    // Header row (`│ Entry     │ Type │`).
    assert!(lines[1].starts_with("│ "));
    assert!(lines[1].ends_with(" │"));
    assert!(lines[1].contains("Entry"));
    assert!(lines[1].contains("Type"));

    // Separator line under the header (`├───┼───┤`).
    let sep = &lines[2];
    assert!(sep.starts_with('├') && sep.ends_with('┤'));
    assert_eq!(sep.matches('┼').count(), 1);
    assert!(
        sep.chars()
            .all(|c| c == '─' || c == '┼' || c == '├' || c == '┤')
    );
    assert_eq!(line_width(&text.lines[2]), line_width(&text.lines[1]));

    // Bottom border (`└───┴───┘`).
    assert!(lines[5].starts_with('└') && lines[5].ends_with('┘'));
    assert_eq!(lines[5].matches('┴').count(), 1);

    let char_find = |line: &str, pat: &str| {
        line.find(pat)
            .map(|byte_idx| line[..byte_idx].chars().count())
    };
    let type_col = char_find(&lines[1], "Type").expect("header cell `Type`");

    // Body rows: every column starts at the same visual column as in the
    // header, and every line has the same total display width.
    assert_eq!(char_find(&lines[1], "Entry"), Some(2));
    assert_eq!(char_find(&lines[3], "foo"), Some(2));
    assert_eq!(char_find(&lines[4], "longentry"), Some(2));
    assert_eq!(char_find(&lines[3], "bar"), Some(type_col));
    assert_eq!(char_find(&lines[4], "baz"), Some(type_col));
    for line in &text.lines {
        assert_eq!(line_width(line), line_width(&text.lines[1]));
    }

    // Columns are separated by `│`, the separator carries `┼`, and raw pipe
    // markup is never dumped as plain text.
    assert!(lines.iter().all(|line| !line.contains('|')));
}

#[test]
fn tight_list_items_keep_bold_italic_and_no_phantom_punctuation_spaces() {
    let md = "- **New signature:** `fibonacci(n, depth)`\n- *Fallback:* if `depth < n`, computes (`fibonacci(n)`)";
    let text = render(md);
    assert_eq!(text.lines.len(), 2);
    assert_eq!(
        line_text(&text.lines[0]),
        "- New signature: fibonacci(n, depth)"
    );
    assert_eq!(
        line_text(&text.lines[1]),
        "- Fallback: if depth < n, computes (fibonacci(n))"
    );
    assert!(
        text.lines[0]
            .spans
            .iter()
            .any(|s| s.content.contains("New signature:")
                && s.style.add_modifier.contains(Modifier::BOLD)),
        "opening **bold** in tight list item must stay bold"
    );
    assert!(
        text.lines[1]
            .spans
            .iter()
            .any(|s| s.content.contains("Fallback:")
                && s.style.add_modifier.contains(Modifier::ITALIC)),
        "opening *italic* in tight list item must stay italic"
    );
}

#[test]
fn markdown_table_clamps_to_available_width() {
    let renderer = MarkdownRenderer::new();
    let theme = TuiTheme::dark();
    let text = renderer.render(
        "| Long entry one | Type |\n|---------------|------|\n| value         | bar  |",
        &theme,
        20,
    );
    for line in &text.lines {
        assert!(
            line.width() <= 20,
            "table line overflows the width: {:?}",
            line_text(line)
        );
    }
    let rendered = text.lines.iter().map(line_text).collect::<String>();
    let normalized = rendered
        .replace(['│', '┌', '┐', '└', '┘', '─'], "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(normalized.contains("Long entry one: value"));
    assert!(normalized.contains("Type: bar"));
    assert!(!rendered.contains('┼'), "narrow tables use compact rows");
    assert!(
        rendered.contains('┌'),
        "compact rows remain visibly grouped"
    );
}

#[test]
fn markdown_table_accounts_for_blockquote_indent_when_clamping() {
    let text = render_at_width(
        "> | Name | Description |\n> | --- | --- |\n> | 東京 | A deliberately long description |",
        24,
    );

    for line in &text.lines {
        assert!(
            line.width() <= 24,
            "indented table line exceeds terminal width: {:?} ({} columns)",
            line_text(line),
            line.width()
        );
    }

    let rendered = text.lines.iter().map(line_text).collect::<String>();
    let normalized = rendered.replace(['│', '┌', '┐', '└', '┘', '─', ' '], "");
    assert!(normalized.contains("Name:東京"), "rendered: {rendered:?}");
    assert!(
        normalized.contains("Description:Adeliberatelylongdescription"),
        "rendered: {rendered:?}"
    );
    assert!(
        rendered.contains('┌'),
        "fallback rows remain visibly grouped"
    );
}

#[test]
fn markdown_table_stacks_without_losing_content_at_narrow_boundaries() {
    let markdown = "| A | B | C |\n| --- | --- | --- |\n| one | two | three |";

    for width in [8, 20] {
        let text = render_at_width(markdown, width);
        for line in &text.lines {
            assert!(
                line.width() <= width as usize,
                "compact table overflows at width {width}: {:?}",
                line_text(line)
            );
        }
        let rendered = text.lines.iter().map(line_text).collect::<String>();
        let normalized = rendered.replace(['│', '┌', '┐', '└', '┘', '─', ' '], "");
        for value in ["A: one", "B: two", "C: three"] {
            assert!(
                normalized.contains(&value.replace(' ', "")),
                "{value:?} retained at width {width}: {normalized:?}"
            );
        }
        assert!(rendered.contains('┌'));
    }

    // At the exact natural width, the bordered layout fits and remains a
    // three-column table; one column narrower selects the compact fallback.
    let exact_fit = render_at_width(markdown, 21);
    assert!(line_text(&exact_fit.lines[0]).starts_with('┌'));
    assert!(exact_fit.lines.iter().all(|line| line.width() <= 21));
}

#[test]
fn markdown_table_compact_fallback_includes_list_indentation() {
    let text = render_at_width(
        "- | Name | Description |\n  | --- | --- |\n  | Tokyo | a full description |",
        18,
    );
    for line in &text.lines {
        assert!(
            line.width() <= 18,
            "list-indented compact table overflows: {:?}",
            line_text(line)
        );
    }
    let rendered = text.lines.iter().map(line_text).collect::<String>();
    let normalized = rendered.replace(['│', '┌', '┐', '└', '┘', '─', ' '], "");
    assert!(normalized.contains("Name:Tokyo"), "rendered: {rendered:?}");
    assert!(
        normalized.contains("Description:afulldescription"),
        "rendered: {rendered:?}"
    );
}

#[test]
fn wide_checkpoint_table_uses_bordered_vertical_rows_when_it_cannot_fit() {
    let markdown = concat!(
        "| Task | File(s) | Status | Details |\n",
        "|------|---------|--------|---------|\n",
        "| TypeScript code review | `src/types.ts`, `src/demo.ts`, `src/eventService.ts`, `src/profileService.ts`, `src/server.ts`, `src/todoService.ts`, `tsconfig.json`, `package.json` | Verified (agent report received) | Full findings grouped by severity: Critical (none), Major (8 findings incl. immutability violations, no body limit, no timeout, no CORS), Minor (7 findings), Info (5 findings). |\n",
        "| Create test file | `helloworld.txt` | Verified (238 bytes written) | Test file to confirm harness write capability. |",
    );
    let text = render_at_width(markdown, 80);
    let lines: Vec<String> = text.lines.iter().map(line_text).collect();

    assert!(lines.iter().all(|line| Span::raw(line).width() <= 80));
    assert_eq!(lines.iter().filter(|line| line.starts_with('┌')).count(), 2);
    assert_eq!(lines.iter().filter(|line| line.starts_with('└')).count(), 2);
    for line in &text.lines {
        if line_text(line).starts_with('│') {
            assert_eq!(line.width(), 80, "vertical card rail must align: {line:?}");
        }
    }

    let content = lines
        .join(" ")
        .replace(['│', '┌', '┐', '└', '┘', '─'], "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for expected in [
        "Task: TypeScript code review",
        "File(s): src/types.ts",
        "Status: Verified (agent report received)",
        "Details: Full findings grouped by severity:",
        "no body limit, no timeout, no CORS",
        "Info (5 findings).",
        "Task: Create test file",
        "Details: Test file to confirm harness write capability.",
    ] {
        assert!(
            content.contains(expected),
            "missing {expected:?}: {content:?}"
        );
    }
}

#[test]
fn markdown_table_keeps_display_columns_aligned_with_wide_cells() {
    let text = render_at_width(
        "| 名前 | Value |\n| --- | --- |\n| 東京 | 42 |\n| 🧭 | 100 |",
        40,
    );
    let lines: Vec<String> = text.lines.iter().map(line_text).collect();
    assert_eq!(text.lines.len(), 6);

    // Measure border positions in terminal columns rather than UTF-8 bytes or
    // Unicode scalar values; CJK and emoji occupy more than one cell.
    let display_positions = |line: &str, marker: char| {
        let mut column = 0;
        let mut positions = Vec::new();
        for ch in line.chars() {
            if ch == marker {
                positions.push(column);
            }
            column += Span::raw(ch.to_string()).width();
        }
        positions
    };
    let header_columns = display_positions(&lines[1], '│');
    assert_eq!(header_columns.len(), 3);
    for row in &lines[3..5] {
        assert_eq!(
            display_positions(row, '│'),
            header_columns,
            "vertical rules align with wide text: {row:?}"
        );
    }
    for (line, rendered) in text.lines.iter().zip(&lines) {
        assert_eq!(line.width(), Span::raw(rendered.as_str()).width());
        assert_eq!(line.width(), text.lines[1].width());
    }
}

#[test]
fn markdown_lone_pipe_stays_a_paragraph() {
    let text = render("| just a pipe, not a table");
    assert_eq!(text.lines.len(), 1);
    assert_eq!(line_text(&text.lines[0]), "| just a pipe, not a table");
}

#[test]
fn hard_and_soft_breaks() {
    // Two trailing spaces force a hard break.
    let text = render("foo  \nbar");
    assert_eq!(text.lines.len(), 2);
    assert_eq!(line_text(&text.lines[0]), "foo");
    assert_eq!(line_text(&text.lines[1]), "bar");

    // A plain newline is a soft break and joins the text.
    let text = render("foo\nbar");
    assert_eq!(text.lines.len(), 1);
    assert_eq!(line_text(&text.lines[0]), "foo bar");
}

#[test]
fn long_lines_wrap_at_width() {
    let renderer = MarkdownRenderer::new();
    let theme = TuiTheme::dark();
    let text = renderer.render(
        "aaa bbb ccc ddd eee fff ggg hhh iii jjj kkk lll",
        &theme,
        24,
    );
    assert!(text.lines.len() > 1, "text wraps: {:?}", text.lines);
    for line in &text.lines {
        assert!(
            line.width() <= 24,
            "no line exceeds the width: {:?}",
            line_text(line)
        );
    }

    // Long code lines retain the existing fixed-width truncation behavior.
    let renderer = MarkdownRenderer::new();
    let theme = TuiTheme::dark();
    let text = renderer.render("```text\nfoooobaaaar boooobaaaarr\n```", &theme, 20);
    let content_lines: Vec<String> = text.lines[1..].iter().map(line_text).collect();
    assert_eq!(
        content_lines.len(),
        1,
        "over-long code line truncates: {content_lines:?}"
    );
    assert!(content_lines[0].starts_with("▎ foooobaaaar booo"));
    assert!(text.lines[1].width() <= 20);
}

#[test]
fn renderer_is_send_sync_and_static() {
    fn assert_send_sync_static<T: Send + Sync + 'static>() {}
    assert_send_sync_static::<MarkdownRenderer>();

    let renderer = MarkdownRenderer::new();
    let theme = TuiTheme::dark();
    let text = renderer.render("# heading", &theme, 80);
    assert!(!text.lines.is_empty());
}

#[test]
fn lazy_initialization_works_across_multiple_renders() {
    let renderer = MarkdownRenderer::new();
    let theme = TuiTheme::dark();

    let first = renderer.render("**bold**", &theme, 80);
    assert_eq!(line_text(&first.lines[0]), "bold");

    let second = renderer.render("*italic*", &theme, 120);
    assert_eq!(line_text(&second.lines[0]), "italic");
}
