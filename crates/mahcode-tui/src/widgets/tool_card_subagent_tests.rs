use super::*;

use std::time::Instant;

use ratatui::style::Color;
use serde_json::json;

fn theme() -> TuiTheme {
    TuiTheme::dark()
}

#[test]
fn elapsed_time_uses_compact_human_friendly_units() {
    for (seconds, expected) in [
        (0, "1s"),
        (1, "1s"),
        (59, "59s"),
        (60, "1m 0s"),
        (105, "1m 45s"),
        (2_739, "45m 39s"),
        (3_600, "1h"),
        (3_660, "1h 1m"),
    ] {
        assert_eq!(format_elapsed(Duration::from_secs(seconds)), expected);
    }
}

#[test]
fn active_card_shows_name_duration_and_known_model_without_delegated_prompt() {
    let mut state = ToolCardState::subagent(
        "typescript-coder",
        "A long initial prompt that must not appear in the transcript card",
    );
    state.subagent_started_at = Some(Instant::now() - Duration::from_secs(105));
    state.subagent_model_id = Some("anthropic/claude-sonnet-4".into());

    let lines = render_at_frame(&state, &theme(), 90, 0);
    let text = lines
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");

    assert_eq!(lines.len(), 4);
    assert!(text.contains("Typescript Coder"));
    assert!(text.contains("Running"));
    assert!(text.contains("1m 45s"));
    assert!(text.contains("anthropic/claude-sonnet-4"));
    assert!(!text.contains("A long initial prompt"));
}

#[test]
fn explicit_model_argument_is_used_until_effective_child_model_is_hydrated() {
    let mut state = ToolCardState::subagent("coder", "task");
    state.arguments["model"] = json!("provider/requested-model");
    state.subagent_model_id = Some("provider/effective-model".into());

    let text = render_at_frame(&state, &theme(), 100, 0)
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");

    assert!(text.contains("provider/effective-model"));
    assert!(!text.contains("provider/requested-model"));
}

#[test]
fn unavailable_model_and_timing_are_labeled_without_guessing() {
    let state = ToolCardState::subagent("coder", "private delegated prompt");
    let text = render_at_frame(&state, &theme(), 100, 0)
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");

    assert!(text.contains("time unavailable"));
    assert!(text.contains("model unavailable"));
    assert!(!text.contains("private delegated prompt"));
    assert!(!text.contains("parent"));
}

#[test]
fn completed_card_freezes_duration_and_animation() {
    let mut state = ToolCardState::subagent("reviewer", "task");
    state.subagent_started_at = Some(Instant::now() - Duration::from_secs(2));
    state.completed = true;
    state.finish_subagent_timer();

    let first = render_at_frame(&state, &theme(), 72, 0);
    std::thread::sleep(Duration::from_millis(5));
    let later = render_at_frame(&state, &theme(), 72, 100);

    assert_eq!(first, later);
    let text = first
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("Completed"));
    assert!(text.contains("2s"));
}

#[test]
fn failure_and_unknown_status_remain_visually_distinct_and_static() {
    let failed = ToolCardState::subagent("reviewer", "task").with_error();
    let failed_lines = render_at_frame(&failed, &theme(), 64, 0);
    let failed_text = failed_lines
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(failed_text.contains("Failed"));
    assert!(
        failed_lines[1]
            .spans
            .iter()
            .any(|span| span.content.contains('×'))
    );
    assert!(
        failed_lines[1]
            .spans
            .iter()
            .any(|span| span.style.fg == Some(theme().danger))
    );

    let mut unknown = ToolCardState::subagent("reviewer", "task");
    unknown.arguments["mode"] = json!("background");
    unknown.completed = true;
    let unknown = unknown.with_unknown_subagent_status();
    let unknown_first = render_at_frame(&unknown, &theme(), 64, 0);
    let unknown_later = render_at_frame(&unknown, &theme(), 64, 100);
    assert_eq!(unknown_first, unknown_later);
    assert!(unknown_first.iter().any(|line| {
        line.spans
            .iter()
            .any(|span| span.content.contains("Status unknown"))
    }));
    assert!(
        unknown_first[1]
            .spans
            .iter()
            .any(|span| span.style.fg == Some(theme().text_muted))
    );
    assert_ne!(theme().danger, Color::Reset);
}

#[test]
fn live_card_border_advances_while_running() {
    let state = ToolCardState::subagent("researcher", "task");
    let first = render_at_frame(&state, &theme(), 48, 0);
    let later = render_at_frame(&state, &theme(), 48, 1);
    assert_ne!(first[0], later[0]);
}
