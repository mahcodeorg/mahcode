//! Tolerant parsing and near-duplicate detection.

use crate::bot_context::{ContextItem, render};
use crate::bot_context_extract::{extract_input, near_duplicate, parse_edits, parse_supported};
use crate::bot_context_review::SOFT_TARGET_CHARS;

#[test]
fn edits_are_found_inside_fences_and_prose() {
    for reply in [
        "{\"edits\":[{\"op\":\"confirm\"}]}",
        "Here you go {see below}:\n```json\n{\"edits\":[{\"op\":\"confirm\"}]}\n```\nDone.",
        "[{\"op\":\"confirm\"}]",
    ] {
        assert_eq!(parse_edits(reply).unwrap().len(), 1, "{reply}");
    }
    assert!(parse_edits("{\"edits\":[]}").unwrap().is_empty());
    assert!(parse_edits("no changes").is_none());
    assert_eq!(
        parse_supported("ok {\"supported\":[1,\"3\"]}")
            .unwrap()
            .len(),
        2
    );
    assert!(parse_supported("all good").is_none());
}

#[test]
fn duplicates_must_agree_on_numbers_and_paths() {
    assert!(near_duplicate(
        "The daemon listens on port 4040.",
        "the daemon listens on port 4040"
    ));
    assert!(!near_duplicate(
        "The production daemon on the build host listens on port 4040",
        "The production daemon on the build host listens on port 4041"
    ));
}

#[test]
fn extract_input_includes_budget_notice_only_above_soft_target() {
    let make = |id: usize, text: &str| ContextItem {
        id: format!("id-{id}"),
        section: "decisions".into(),
        text: text.into(),
        status: "active".into(),
        pinned: false,
        edited_by: "bot".into(),
        source_message_id: None,
        source_quote: None,
        created_at: id as i64,
        updated_at: id as i64,
        confirmed_at: None,
    };
    let small = vec![make(1, "Short item")];
    let (small_input, _) = extract_input(&small, &[]);
    assert!(!small_input.contains("Budget notice:"));

    let long = "word ".repeat(90);
    let big: Vec<ContextItem> = (0..15).map(|i| make(i, &long)).collect();
    assert!(render(&big).chars().count() > SOFT_TARGET_CHARS);
    let (big_input, _) = extract_input(&big, &[]);
    assert!(big_input.contains("Budget notice:"));
    assert!(big_input.contains("target ≤ 6000"));
}
