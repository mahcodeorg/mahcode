use std::collections::HashSet;

use super::selection::{ClickModifiers, SelectionState, apply_row_click_selection};

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

fn set(list: &[&str]) -> HashSet<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn plain_click_returns_none() {
    let state = SelectionState {
        selected: set(&["s1"]),
        anchor: Some("s1".to_owned()),
    };
    let next = apply_row_click_selection(
        &state,
        "s2",
        &ids(&["s1", "s2", "s3"]),
        ClickModifiers::default(),
        None,
    );
    assert_eq!(next, None);
}

#[test]
fn cmd_or_ctrl_toggles_and_sets_anchor() {
    let ordered = ids(&["s1", "s2", "s3"]);
    let s1 = apply_row_click_selection(
        &SelectionState::default(),
        "s2",
        &ordered,
        ClickModifiers {
            meta: true,
            ..Default::default()
        },
        None,
    )
    .expect("meta click");
    assert_eq!(s1.selected, set(&["s2"]));
    assert_eq!(s1.anchor.as_deref(), Some("s2"));

    let s2 = apply_row_click_selection(
        &s1,
        "s3",
        &ordered,
        ClickModifiers {
            ctrl: true,
            ..Default::default()
        },
        None,
    )
    .expect("ctrl click");
    assert_eq!(s2.selected, set(&["s2", "s3"]));
    assert_eq!(s2.anchor.as_deref(), Some("s3"));

    let s3 = apply_row_click_selection(
        &s2,
        "s2",
        &ordered,
        ClickModifiers {
            meta: true,
            ..Default::default()
        },
        None,
    )
    .expect("toggle off");
    assert_eq!(s3.selected, set(&["s3"]));
    assert_eq!(s3.anchor.as_deref(), Some("s2"));
}

#[test]
fn shift_click_selects_range_from_anchor_or_fallback() {
    let ordered = ids(&["s1", "s2", "s3", "s4"]);
    let from_fallback = apply_row_click_selection(
        &SelectionState::default(),
        "s3",
        &ordered,
        ClickModifiers {
            shift: true,
            ..Default::default()
        },
        Some("s1"),
    )
    .expect("shift with fallback");
    assert_eq!(from_fallback.selected, set(&["s1", "s2", "s3"]));
    assert_eq!(from_fallback.anchor.as_deref(), Some("s1"));

    // Reverse direction keeps the same anchor.
    let reverse = apply_row_click_selection(
        &SelectionState {
            selected: set(&["s3"]),
            anchor: Some("s3".to_owned()),
        },
        "s1",
        &ordered,
        ClickModifiers {
            shift: true,
            ..Default::default()
        },
        None,
    )
    .expect("reverse shift");
    assert_eq!(reverse.selected, set(&["s1", "s2", "s3"]));
    assert_eq!(reverse.anchor.as_deref(), Some("s3"));
}

#[test]
fn shift_click_missing_anchor_falls_back_to_clicked() {
    let ordered = ids(&["s1", "s2"]);
    let next = apply_row_click_selection(
        &SelectionState {
            selected: set(&["gone"]),
            anchor: Some("gone".to_owned()),
        },
        "s2",
        &ordered,
        ClickModifiers {
            shift: true,
            ..Default::default()
        },
        None,
    )
    .expect("missing anchor");
    assert_eq!(next.selected, set(&["s2"]));
    assert_eq!(next.anchor.as_deref(), Some("s2"));
}
