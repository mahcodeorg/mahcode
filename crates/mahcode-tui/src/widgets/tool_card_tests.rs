//! Unit tests for the tool card widget.
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `tool_card.rs`.

use super::*;

use ratatui::buffer::CellWidth;
use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};
use ratatui::text::Text;
use ratatui::widgets::Widget;
use serde_json::json;

#[path = "tool_card_source_tests.rs"]
mod source_tests;

fn theme() -> TuiTheme {
    TuiTheme::dark()
}

fn renderer() -> MarkdownRenderer {
    MarkdownRenderer::new()
}

fn render_to_buffer<W: Widget>(widget: W, area: Rect) -> Buffer {
    let mut buf = Buffer::filled(area, Cell::from(' '));
    Widget::render(widget, area, &mut buf);
    buf
}

fn all_text(buf: &Buffer) -> String {
    buf.content()
        .iter()
        .map(|cell| cell.symbol().to_string())
        .collect()
}

#[test]
fn tool_card_state_default_has_expected_fields() {
    let state = ToolCardState::default();
    assert!(state.tool_name.is_empty());
    assert!(state.output.is_none());
    assert!(!state.is_error);
    assert!(!state.is_expanded);
}

#[test]
fn tool_card_state_bash_defaults() {
    let state = ToolCardState::bash("echo hi".to_string());
    assert_eq!(state.tool_name, "bash");
    assert_eq!(state.command(), Some("echo hi"));
    assert_eq!(
        state.arguments.get("command").and_then(|v| v.as_str()),
        Some("echo hi")
    );
    assert!(state.output.is_none());
    assert!(!state.is_error);
    assert!(!state.is_expanded);
}

#[test]
fn tool_card_state_constructors() {
    let read = ToolCardState::read("Cargo.toml");
    assert_eq!(read.tool_name, "read");
    assert_eq!(read.path(), Some("Cargo.toml"));

    let write = ToolCardState::write("out.txt");
    assert_eq!(write.tool_name, "write");
    assert_eq!(write.path(), Some("out.txt"));

    let edit = ToolCardState::edit("a.txt", "-old\n+new".to_string());
    assert_eq!(edit.tool_name, "edit");
    assert_eq!(edit.path(), Some("a.txt"));

    let sub = ToolCardState::subagent("researcher", "find bugs".to_string());
    assert_eq!(sub.tool_name, "subagent");
    assert_eq!(
        sub.arguments.get("task").and_then(|v| v.as_str()),
        Some("find bugs")
    );
}

#[test]
fn subagent_card_uses_terminal_columns_for_wide_text_and_padding() {
    let state = ToolCardState {
        tool_name: "subagent".to_string(),
        arguments: json!({
            "name": "coder",
            "display_name": "前端开发",
            "task": "创建 一个待办列表",
            "mode": "background",
        }),
        ..Default::default()
    };
    let theme = theme();

    for width in [8_u16, 13, 24] {
        let lines = super::tool_card_subagent::render_at_frame(&state, &theme, width, 0);
        assert!(lines.len() >= 4);
        for line in &lines {
            let columns: usize = line
                .styled_graphemes(ratatui::style::Style::default())
                .map(|grapheme| usize::from(grapheme.symbol.cell_width()))
                .sum();
            assert!(
                columns <= usize::from(width),
                "line uses {columns} columns in a {width}-column card: {line:?}"
            );
        }
        if width >= 8 {
            for line in &lines[1..lines.len() - 1] {
                let columns: usize = line
                    .styled_graphemes(ratatui::style::Style::default())
                    .map(|grapheme| usize::from(grapheme.symbol.cell_width()))
                    .sum();
                assert_eq!(columns, usize::from(width));
            }
        }
    }
}

#[test]
fn subagent_prompt_preview_wraps_300_characters_without_crossing_card_edges() {
    let prompt =
        "建立 一个 todo application with robust local storage and keyboard navigation. ".repeat(12);
    let state = ToolCardState::subagent("todo-app-builder", prompt);

    for width in [18_u16, 84] {
        let lines = tool_card_subagent::render_at_frame(&state, &theme(), width, 0);
        assert_eq!(lines.len(), 4, "the card stays compact and prompt-free");
        assert!(
            !lines
                .iter()
                .flat_map(|line| &line.spans)
                .any(|span| span.content.contains("todo application"))
        );
        for line in &lines {
            let columns: usize = line
                .styled_graphemes(Style::default())
                .map(|grapheme| usize::from(grapheme.symbol.cell_width()))
                .sum();
            assert!(columns <= usize::from(width));
        }

        // Leave sentinel columns on both sides of the allocated card. The
        // right border must land on its final column and no content may leak
        // into the space after it.
        let x = 3;
        let height = lines.len() as u16;
        let mut buffer = Buffer::empty(Rect::new(0, 0, width + x + 2, height));
        let area = Rect::new(x, 0, width, height);
        ratatui::widgets::Paragraph::new(Text::from(lines.clone())).render(area, &mut buffer);
        assert_eq!(buffer[(x, 0)].symbol(), "┌");
        assert_eq!(buffer[(area.right() - 1, 0)].symbol(), "┐");
        assert_eq!(buffer[(x, height - 1)].symbol(), "└");
        assert_eq!(buffer[(area.right() - 1, height - 1)].symbol(), "┘");
        for row in 0..height {
            for column in area.right()..buffer.area.right() {
                assert_eq!(buffer[(column, row)].symbol(), " ");
            }
        }
    }
}

#[test]
fn tool_card_state_chaining() {
    let state = ToolCardState::bash("x")
        .with_output("ok".to_string())
        .with_error();
    assert_eq!(state.output.as_deref(), Some("ok"));
    assert!(state.is_error);
}

#[test]
fn tool_card_title_shows_status_icon_and_argument() {
    // Completed read card: a single title row, no duplicate "Read ..." body row.
    let read = ToolCardState::read("Cargo.toml").with_output("content".to_string());
    let widget = ToolCardWidget {
        state: &read,
        theme: &theme(),
        renderer: &renderer(),
    };
    let buf = render_to_buffer(widget, Rect::new(0, 0, 80, 6));
    let text = all_text(&buf);
    assert!(text.contains("● read Cargo.toml"));
    assert!(!text.contains("Read "));
    assert!(!text.contains("content"));

    // Write cards use their dedicated file presentation immediately.
    let write = ToolCardState {
        arguments: json!({ "path": "out.txt", "content": "written" }),
        ..ToolCardState::write("out.txt")
    };
    let widget = ToolCardWidget {
        state: &write,
        theme: &theme(),
        renderer: &renderer(),
    };
    let buf = render_to_buffer(widget, Rect::new(0, 0, 80, 6));
    let text = all_text(&buf);
    assert!(text.contains("← Write out.txt"));
    assert!(text.contains("written"));

    // Running read card shows the path in the title row too.
    let running = ToolCardState::read("src/main.rs");
    let widget = ToolCardWidget {
        state: &running,
        theme: &theme(),
        renderer: &renderer(),
    };
    let buf = render_to_buffer(widget, Rect::new(0, 0, 80, 3));
    let text = all_text(&buf);
    assert!(text.contains("● read src/main.rs"));

    // Running bash card shows the command in the title row.
    let running_bash = ToolCardState::bash("echo hi");
    let widget = ToolCardWidget {
        state: &running_bash,
        theme: &theme(),
        renderer: &renderer(),
    };
    let buf = render_to_buffer(widget, Rect::new(0, 0, 80, 3));
    let text = all_text(&buf);
    assert!(text.contains("● bash echo hi"));

    // Error edit card.
    let errored = ToolCardState::edit("a.txt", "".to_string()).with_error();
    let widget = ToolCardWidget {
        state: &errored,
        theme: &theme(),
        renderer: &renderer(),
    };
    let buf = render_to_buffer(widget, Rect::new(0, 0, 80, 3));
    let text = all_text(&buf);
    assert!(text.contains("● edit a.txt"));
}

#[test]
fn tool_card_output_truncates_after_five_lines() {
    let mut state = ToolCardState::bash("ls")
        .with_output("a.txt\nb.txt\nc.txt\nd.txt\ne.txt\nf.txt\n".to_string());
    state.toggle_expand();
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let buf = render_to_buffer(widget, Rect::new(0, 0, 80, 20));
    let text = all_text(&buf);
    assert!(text.contains("a.txt"));
    assert!(text.contains("e.txt"));
    assert!(text.contains("f.txt"));
}

#[test]
fn expanded_tool_card_shows_complete_output_after_preview() {
    let mut state = ToolCardState::bash("ls")
        .with_output("a.txt\nb.txt\nc.txt\nd.txt\ne.txt\nf.txt\n".to_string());
    state.toggle_expand();
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let buf = render_to_buffer(widget, Rect::new(0, 0, 80, 20));
    let text = all_text(&buf);

    assert!(text.contains("f.txt"));
    assert!(text.contains("click to collapse"));
}

#[test]
fn tool_card_state_toggle_expand() {
    let mut state = ToolCardState::bash("x");
    assert!(!state.is_expanded);
    state.toggle_expand();
    assert!(state.is_expanded);
    state.toggle_expand();
    assert!(!state.is_expanded);
}

#[test]
fn tool_card_widget_renders_bash_card() {
    let state = ToolCardState::bash("echo hello");
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let area = Rect::new(0, 0, 60, 6);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    // The command lives in the single-line title only, never as a `$ ...` row.
    assert!(text.contains("bash"));
    assert!(!text.contains("$ echo hello"));
    assert!(text.contains("● bash echo hello"));
}

#[test]
fn tool_card_widget_border_is_danger_on_error() {
    let state = ToolCardState::bash("x").with_error();
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let area = Rect::new(0, 0, 20, 5);
    let buf = render_to_buffer(widget, area);
    assert_eq!(buf.content()[0].style().fg, Some(theme().danger));
}

#[test]
fn tool_card_widget_renders_output_when_expanded() {
    let mut state = ToolCardState::bash("ls").with_output("a.txt\nb.txt\nc.txt".to_string());
    state.toggle_expand();
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let area = Rect::new(0, 0, 80, 20);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    // The command is only in the title row; the expanded body shows stdout.
    assert!(!text.contains("$ ls"));
    assert!(text.contains("stdout"));
    assert!(text.contains("a.txt"));
    assert!(text.contains("b.txt"));
    assert!(text.contains("c.txt"));
}

#[test]
fn tool_card_widget_shows_short_output_when_collapsed() {
    let state = ToolCardState::bash("ls").with_output("secret".to_string());
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let area = Rect::new(0, 0, 80, 10);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(!text.contains("secret"));
    assert!(!text.contains("hidden"));
}

#[test]
fn expanded_shell_card_shows_the_full_long_command() {
    let command = "grep -R pattern /workspace/a/long/path/that/does/not/fit/in/the/summary --include=*.rs --tail-marker";
    let mut state = ToolCardState::bash(command);
    let collapsed = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    }
    .render_lines(32);
    assert_eq!(collapsed.len(), 1);
    assert!(!collapsed[0].to_string().contains("--tail-marker"));

    state.toggle_expand();
    let expanded = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    }
    .render_lines(32);
    let expanded_text = expanded
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("");
    assert!(expanded_text.contains("--tail-marker"));
}

#[test]
fn collapsed_shell_summary_flattens_multiline_and_terminal_controls() {
    let state = ToolCardState::bash("echo one\n\u{1b}[31mprintf two\u{1b}[0m\u{7}");
    let lines = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    }
    .render_lines(80);

    assert_eq!(lines.len(), 1);
    let title = lines[0].to_string();
    assert!(title.contains("echo one printf two"), "{title:?}");
    assert!(!title.contains('\n'));
    assert!(!title.contains('\u{1b}'));
    assert!(!title.contains("[31m"));
}

#[test]
fn read_card_hides_contents_until_expanded() {
    let state = ToolCardState {
        tool_name: "read".into(),
        arguments: json!({ "path": "src/main.rs", "offset": 12, "limit": 4 }),
        output: Some("fn main() {}".into()),
        ..Default::default()
    };
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let buf = render_to_buffer(widget, Rect::new(0, 0, 80, 6));
    let text = all_text(&buf);
    assert!(text.contains("● read src/main.rs"));
    assert!(!text.contains("fn main()"));

    let mut expanded = state;
    expanded.toggle_expand();
    let widget = ToolCardWidget {
        state: &expanded,
        theme: &theme(),
        renderer: &renderer(),
    };
    let buf = render_to_buffer(widget, Rect::new(0, 0, 80, 15));
    let expanded_text = all_text(&buf);
    assert!(expanded_text.contains("\"offset\": 12"));
    assert!(expanded_text.contains("\"limit\": 4"));
    assert!(expanded_text.contains("fn main() {}"));
}

#[test]
fn expanded_edit_shows_arguments_and_actual_output_or_error_after_diff() {
    let mut state = ToolCardState {
        tool_name: "edit".into(),
        arguments: json!({ "path": "src/main.rs", "old_string": "old", "new_string": "new" }),
        output: Some("permission denied: write access required".into()),
        is_error: true,
        ..Default::default()
    };
    state.toggle_expand();
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let text = all_text(&render_to_buffer(widget, Rect::new(0, 0, 80, 30)));
    assert!(text.contains("\"old_string\": \"old\""));
    assert!(text.contains("-old"));
    assert!(text.contains("error"));
    assert!(text.contains("permission denied: write access required"));
}

#[test]
fn failed_edit_output_is_not_misrendered_as_a_patch() {
    let mut state = ToolCardState::edit("src/main.rs", "")
        .with_output("-not a diff\n+permission denied")
        .with_error();
    state.toggle_expand();
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let buf = render_to_buffer(widget, Rect::new(0, 0, 80, 12));
    let text = all_text(&buf);
    assert!(text.contains("-not a diff"));
    assert!(text.contains("permission denied"));
    assert!(!buf.content().iter().any(|cell| {
        matches!(
            cell.style().bg,
            Some(Color::Rgb(50, 20, 20)) | Some(Color::Rgb(20, 50, 20))
        )
    }));
}

#[test]
fn ordinary_tool_kinds_collapse_while_subagents_keep_their_card() {
    let states = [
        ToolCardState::bash("grep -R pattern src"),
        ToolCardState::read("src/main.rs"),
        ToolCardState::write("out.txt"),
        ToolCardState {
            tool_name: "skill".into(),
            arguments: json!({ "action": "load", "name": "agent-authoring" }),
            ..Default::default()
        },
        ToolCardState {
            tool_name: "grep".into(),
            arguments: json!({ "pattern": "TODO" }),
            ..Default::default()
        },
        ToolCardState::subagent("reviewer", "review the change"),
    ];

    for state in states {
        let widget = ToolCardWidget {
            state: &state,
            theme: &theme(),
            renderer: &renderer(),
        };
        let lines = widget.render_lines(80);
        let expected_rows = if matches!(state.tool_name.as_str(), "subagent" | "spawn_agent")
            || (state.tool_name == "write" && state.arguments.get("content").is_some())
        {
            4
        } else if state.tool_name == "write" {
            2
        } else {
            1
        };
        assert_eq!(
            lines.len(),
            expected_rows,
            "unexpected collapsed row count for {}",
            state.tool_name,
        );
        let title = lines[0].to_string();
        assert!(!title.contains("review the change"));
    }
}

#[test]
fn tool_status_dot_mutes_success_preserves_red_failure_and_dims_summary() {
    let completed = ToolCardState::bash("ls").with_output("ok");
    let failed = ToolCardState::bash("ls").with_error();
    let running = ToolCardState::bash("ls");

    for (state, color) in [
        (completed, theme().success_muted),
        (failed, theme().danger),
        (running, theme().accent),
    ] {
        let widget = ToolCardWidget {
            state: &state,
            theme: &theme(),
            renderer: &renderer(),
        };
        let line = widget.render_lines(80).remove(0);
        assert_eq!(line.spans[0].content, "●");
        assert_eq!(line.spans[0].style.fg, Some(color));
        assert!(line.spans[3].style.add_modifier.contains(Modifier::DIM));
    }

    assert_ne!(theme().success_muted, theme().success);
}

#[test]
fn expanded_failed_write_shows_its_diagnostic() {
    let mut state = ToolCardState::write("restricted.txt")
        .with_output("permission denied: cannot write restricted.txt")
        .with_error();
    state.toggle_expand();
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let buf = render_to_buffer(widget, Rect::new(0, 0, 80, 6));
    let text = all_text(&buf);
    assert!(text.contains("● write restricted.txt"));
    assert!(text.contains("error"));
    assert!(text.contains("permission denied"));
}

#[test]
fn todo_card_is_one_line_until_expanded_then_shows_meaningful_details() {
    let state = ToolCardState {
        tool_name: "todo".to_string(),
        arguments: json!({
            "action": "add",
            "title": "Create test agent profile",
            "status": "completed"
        }),
        output: Some("[ ] 1 Create test agent profile".to_string()),
        images: Vec::new(),
        is_error: false,
        completed: true,
        is_expanded: false,
        subagent_session_id: None,
        subagent_model_id: None,
        subagent_started_at: None,
        subagent_elapsed: None,
    };
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let buf = render_to_buffer(widget, Rect::new(0, 0, 100, 6));
    let text = all_text(&buf);
    assert!(text.contains("● todo add: Create test agent profile"));
    assert!(!text.contains("\"action\""));
    assert!(!text.contains("[ ] 1 Create test agent profile"));

    let mut expanded = state;
    expanded.toggle_expand();
    let widget = ToolCardWidget {
        state: &expanded,
        theme: &theme(),
        renderer: &renderer(),
    };
    let buf = render_to_buffer(widget, Rect::new(0, 0, 100, 10));
    let text = all_text(&buf);
    assert!(text.contains("action: add"));
    assert!(text.contains("status: completed"));
    assert!(text.contains("result"));
    assert!(text.contains("[ ] 1 Create test agent profile"));
}

#[test]
fn tool_card_widget_diff_colors() {
    let mut state = ToolCardState {
        tool_name: "edit".into(),
        arguments: json!({ "path": "a.txt", "patch": "-removed line\n+added line\n context" }),
        output: Some("edit complete".into()),
        ..Default::default()
    };
    state.toggle_expand();
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let area = Rect::new(0, 0, 80, 30);
    let buf = render_to_buffer(widget, area);

    let removed_bg = buf
        .content()
        .iter()
        .any(|cell| cell.style().bg == Some(Color::Rgb(50, 20, 20)));
    let removed_fg = buf
        .content()
        .iter()
        .any(|cell| cell.style().fg == Some(Color::Rgb(255, 0, 0)));
    let added_bg = buf
        .content()
        .iter()
        .any(|cell| cell.style().bg == Some(Color::Rgb(20, 50, 20)));
    let added_fg = buf
        .content()
        .iter()
        .any(|cell| cell.style().fg == Some(Color::Rgb(0, 255, 0)));
    assert!(removed_bg, "removed lines get a dark red background");
    assert!(removed_fg, "removed lines get red text");
    assert!(added_bg, "added lines get a dark green background");
    assert!(added_fg, "added lines get green text");

    // Backgrounds run full width: the padding cell at the right edge is still colored.
    assert!(
        buf.content().iter().any(|cell| {
            cell.style().bg == Some(Color::Rgb(50, 20, 20)) && cell.symbol() == " "
        })
    );
    assert!(
        buf.content().iter().any(|cell| {
            cell.style().bg == Some(Color::Rgb(20, 50, 20)) && cell.symbol() == " "
        })
    );

    // Gutter line numbers are dim muted text.
    assert!(buf.content().iter().any(|cell| {
        cell.symbol() == "1"
            && cell.style().fg == Some(theme().text_muted)
            && cell.style().add_modifier.contains(Modifier::DIM)
    }));
}

#[test]
fn tool_card_diff_truncates_after_five_lines() {
    let patch = (0..12)
        .map(|i| format!(" line {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut state = ToolCardState {
        tool_name: "edit".into(),
        arguments: json!({ "path": "a.txt", "patch": patch }),
        output: Some("edit complete".into()),
        ..Default::default()
    };
    state.toggle_expand();
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let buf = render_to_buffer(widget, Rect::new(0, 0, 80, 40));
    let text = all_text(&buf);

    assert!(text.contains("← Edit a.txt"));
    assert!(text.contains("line 0"));
    assert!(text.contains("line 4"));
    assert!(text.contains("line 5"));
    assert!(text.contains("line 11"));
}

#[test]
fn tool_card_widget_renders_subagent_delegation_header() {
    // Subagent delegation has its own compact, inspectable card instead of
    // the plain one-line tool summary used by ordinary calls.
    let running = ToolCardState::subagent("researcher", "find bugs".to_string());
    let widget = ToolCardWidget {
        state: &running,
        theme: &theme(),
        renderer: &renderer(),
    };
    assert_eq!(widget.render_lines(80).len(), 4);
    let buf = render_to_buffer(widget, Rect::new(0, 0, 80, 6));
    let text = all_text(&buf);
    assert!(text.contains("┌"));
    assert!(text.contains("Researcher"));
    assert!(!text.contains("find bugs"));

    // Completed subagents settle into a stable success card.
    let mut completed = ToolCardState::subagent("researcher", "find bugs".to_string());
    completed.completed = true;
    let settled_a = tool_card_subagent::render_at_frame(&completed, &theme(), 80, 0);
    let settled_b = tool_card_subagent::render_at_frame(&completed, &theme(), 80, 11);
    assert_eq!(settled_a, settled_b);
    assert!(
        settled_a
            .iter()
            .any(|line| line.spans.iter().any(|span| span.content.contains('✓')))
    );

    // Failed subagent uses the failure dot.
    let failed = ToolCardState::subagent("researcher", "find bugs".to_string()).with_error();
    let failed_lines = tool_card_subagent::render_at_frame(&failed, &theme(), 80, 0);
    assert!(
        failed_lines
            .iter()
            .any(|line| line.spans.iter().any(|span| span.content.contains('×')))
    );
    assert!(
        failed_lines[0]
            .spans
            .iter()
            .any(|span| span.style.fg == Some(theme().danger))
    );
}

#[test]
fn subagent_card_uses_parent_supplied_title_and_animates_only_while_running() {
    let mut state = ToolCardState::subagent("todo-app-builder", "Create a todo list".to_string());
    state.arguments["title"] = json!("Todo List Builder");
    let first = tool_card_subagent::render_at_frame(&state, &theme(), 48, 0);
    let later = tool_card_subagent::render_at_frame(&state, &theme(), 48, 1);
    assert!(first.iter().any(|line| {
        line.spans
            .iter()
            .any(|span| span.content.contains("Todo List Builder"))
    }));
    assert!(!first.iter().any(|line| {
        line.spans
            .iter()
            .any(|span| span.content.contains("Create a todo list"))
    }));
    assert_ne!(
        first[0], later[0],
        "the border trail visibly advances on each animation tick"
    );
    let animation_theme = theme();
    let bright_cells = first
        .iter()
        .flat_map(|line| &line.spans)
        .filter(|span| span.style.fg == Some(animation_theme.accent))
        .count();
    let trail_cells = first
        .iter()
        .flat_map(|line| &line.spans)
        .filter(|span| span.style.fg == Some(animation_theme.success_muted))
        .count();
    assert!(
        bright_cells >= 5,
        "the bright snake head should span several cells"
    );
    assert!(
        trail_cells >= 8,
        "the contrasting tail should be clearly visible"
    );

    state.completed = true;
    let settled_first = tool_card_subagent::render_at_frame(&state, &theme(), 48, 0);
    let settled_later = tool_card_subagent::render_at_frame(&state, &theme(), 48, 48);
    assert_eq!(settled_first, settled_later);
}

#[test]
fn subagent_snake_advances_at_twelve_millisecond_intervals() {
    assert_eq!(tool_card_subagent::animation_frame(11), 0);
    assert_eq!(tool_card_subagent::animation_frame(12), 1);
    assert_eq!(tool_card_subagent::animation_frame(48), 4);
}

#[test]
fn restored_subagent_with_unknown_status_is_static_and_neutral() {
    let mut state = ToolCardState::subagent("researcher", "Find the answer");
    state.arguments["mode"] = json!("background");
    state.subagent_session_id = Some(mahcode_core::SessionId::new());
    state.completed = true;
    let state = state.with_unknown_subagent_status();

    let first = tool_card_subagent::render_at_frame(&state, &theme(), 48, 0);
    let later = tool_card_subagent::render_at_frame(&state, &theme(), 48, 48);

    assert!(
        first
            .iter()
            .any(|line| { line.spans.iter().any(|span| span.content.contains('?')) })
    );
    assert_eq!(first, later, "unknown status must not animate");
    assert!(first[1].spans.iter().any(|span| {
        span.content.contains("Researcher") && span.style.fg == Some(theme().text_muted)
    }));
}

#[test]
fn tool_card_state_command_reads_command_or_cmd() {
    // `command()` prefers `command` and falls back to `cmd`.
    let state = ToolCardState {
        tool_name: "shell".to_string(),
        arguments: json!({ "command": "cargo test" }),
        ..Default::default()
    };
    assert_eq!(state.command(), Some("cargo test"));

    let state = ToolCardState {
        tool_name: "shell".to_string(),
        arguments: json!({ "cmd": "cargo test" }),
        ..Default::default()
    };
    assert_eq!(state.command(), Some("cargo test"));

    // Missing both keys yields None.
    let state = ToolCardState::default();
    assert_eq!(state.command(), None);
}

#[test]
fn tool_card_widget_renders_shell_card() {
    let state = ToolCardState {
        tool_name: "shell".to_string(),
        arguments: json!({ "command": "cargo test" }),
        ..Default::default()
    };
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let area = Rect::new(0, 0, 60, 6);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("shell"));
    assert!(text.contains("cargo test"));
    assert!(text.contains("● shell cargo test"));
    assert!(!text.contains("null"));
}

#[test]
fn tool_card_title_shows_shell_command_when_completed() {
    let state = ToolCardState {
        tool_name: "shell".to_string(),
        arguments: json!({ "cmd": "cargo test" }),
        output: Some("ok".to_string()),
        ..Default::default()
    };
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let buf = render_to_buffer(widget, Rect::new(0, 0, 80, 3));
    let text = all_text(&buf);
    assert!(text.contains("● shell cargo test"));
    assert!(!text.contains("null"));
}

#[test]
fn tool_card_render_generic_handles_null_arguments() {
    let state = ToolCardState {
        tool_name: "unknown".to_string(),
        arguments: serde_json::Value::Null,
        ..Default::default()
    };
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let buf = render_to_buffer(widget, Rect::new(0, 0, 80, 5));
    let text = all_text(&buf);
    assert!(text.contains("unknown"));
    assert!(!text.contains("null"));
}

#[test]
fn tool_card_widget_renders_diff_from_old_and_new_string_arguments() {
    let mut state = ToolCardState {
        tool_name: "edit".to_string(),
        arguments: json!({
            "path": "hello.txt",
            "old_string": "hello world",
            "new_string": "hello beautiful world"
        }),
        output: Some("Successfully replaced 1 occurrence(s) in hello.txt".to_string()),
        completed: true,
        ..Default::default()
    };
    state.toggle_expand();
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let area = Rect::new(0, 0, 80, 30);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("← Edit hello.txt"));
    assert!(text.contains("-hello world"));
    assert!(text.contains("+hello beautiful world"));
    // Verify colors
    assert!(
        buf.content()
            .iter()
            .any(|cell| cell.style().bg == Some(Color::Rgb(50, 20, 20)))
    );
    assert!(
        buf.content()
            .iter()
            .any(|cell| cell.style().bg == Some(Color::Rgb(20, 50, 20)))
    );
}

#[test]
fn compute_contextual_diff_separates_context_from_added_lines() {
    let (old_start, new_start, entries) =
        compute_contextual_diff(None, "hello world\nhey", "hello world\nhey\nhey");
    assert_eq!(old_start, 2);
    assert_eq!(new_start, 2);
    assert_eq!(
        entries,
        vec![(' ', "hey".to_string()), ('+', "hey".to_string()),]
    );
}

#[test]
fn tool_card_widget_renders_split_diff_block_at_wide_viewport() {
    let mut state = ToolCardState {
        tool_name: "edit".to_string(),
        arguments: json!({
            "path": "hello.txt",
            "old_string": "hello world\nhey",
            "new_string": "hello world\nhey\nhey"
        }),
        completed: true,
        ..Default::default()
    };
    state.toggle_expand();
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let area = Rect::new(0, 0, 100, 30);
    let buf = render_to_buffer(widget, area);
    let text = all_text(&buf);
    assert!(text.contains("← Edit hello.txt"));
    assert!(text.contains("+ hey"));
    // Panel dark background (#141414) and dark green added background (#143214) are present.
    assert!(
        buf.content()
            .iter()
            .any(|c| c.style().bg == Some(Color::Rgb(20, 20, 20)))
    );
    assert!(
        buf.content()
            .iter()
            .any(|c| c.style().bg == Some(Color::Rgb(20, 50, 20)))
    );
}

#[test]
fn session_migration_renders_compact_arrow_title() {
    let state = ToolCardState {
        tool_name: "session_migration".into(),
        arguments: json!({ "from": "Claude Code", "to": "Codex" }),
        completed: true,
        ..Default::default()
    };
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let lines = widget.render_lines(80);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].to_string().contains("session_migration · migrate · Claude Code → Codex"));
}
