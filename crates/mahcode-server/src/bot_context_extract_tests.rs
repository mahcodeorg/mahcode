//! Tolerant parsing and near-duplicate detection.

use crate::bot_context_extract::{near_duplicate, parse_edits, parse_supported};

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
