use serde_json::json;

use super::changes::tool_diff_for;
use super::lines::{DiffKind, Hunk};
use super::rows::{DiffRow, MarkedSegment, build_rows, mark_line_ranges, separator_label};

#[test]
fn marks_changed_words_on_paired_lines() {
    let diff = tool_diff_for(
        "edit",
        &json!({ "path": "x.ts", "old_string": "const a = 1;", "new_string": "const a = 2;" }),
    )
    .expect("expected edit diff");
    let rows = build_rows(&diff.files[0]);
    let del_marked: Vec<&str> = rows
        .iter()
        .find_map(|r| match r {
            DiffRow::Line {
                kind: DiffKind::Del,
                segments,
                ..
            } => Some(
                segments
                    .iter()
                    .filter(|s| s.marked)
                    .map(|s| s.text.as_str())
                    .collect(),
            ),
            _ => None,
        })
        .expect("expected del row");
    assert_eq!(del_marked, vec!["1"]);
}

#[test]
fn labels_hidden_context_between_hunks() {
    let base = Hunk {
        old_start: 1,
        old_lines: 1,
        new_start: 1,
        new_lines: 1,
        lines: Vec::new(),
        skipped_before: Some(0),
    };
    assert_eq!(separator_label(&base, 0, false), None);

    let four = Hunk {
        skipped_before: Some(4),
        ..base.clone()
    };
    assert_eq!(
        separator_label(&four, 1, false).as_deref(),
        Some("⋯ 4 unchanged lines")
    );

    let unknown = Hunk {
        skipped_before: None,
        ..base.clone()
    };
    assert_eq!(separator_label(&unknown, 1, false).as_deref(), Some("⋯"));

    let numbered = Hunk {
        old_start: 9,
        skipped_before: Some(8),
        ..base
    };
    assert_eq!(
        separator_label(&numbered, 0, true).as_deref(),
        Some("@@ -9,1 +1,1 @@  ⋯ 8 unchanged lines")
    );
}

#[test]
fn includes_trailing_skipped_separator() {
    let old = (1..=10)
        .map(|i| format!("l{i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let new = old.replace("l2", "L2");
    let diff = tool_diff_for("edit", &json!({ "old_string": old, "new_string": new }))
        .expect("expected edit diff");
    let rows = build_rows(&diff.files[0]);
    assert_eq!(
        rows.last(),
        Some(&DiffRow::Sep {
            label: "⋯ 5 unchanged lines".to_owned(),
        })
    );
}

#[test]
fn mark_line_ranges_ignores_invalid_utf8_boundaries() {
    let text = "привет";
    // Byte 1 is in the middle of 'п' (2 bytes); it must not panic.
    let segs = mark_line_ranges(text, &[(1, 4)]);
    assert_eq!(
        segs,
        vec![MarkedSegment {
            text: "привет".to_owned(),
            marked: false,
        }]
    );
    assert!(mark_line_ranges("", &[(0, 1)]).is_empty());
}
