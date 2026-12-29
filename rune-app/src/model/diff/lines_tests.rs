use std::time::Instant;

use super::lines::{
    DiffKind, DiffLine, MAX_EDIT_DISTANCE, OpKind, diff_lines, diff_sequence, diff_stats,
    pair_changed_lines, split_lines, to_hunks, trailing_skipped, word_diff,
};

fn chars_vec(text: &str) -> Vec<char> {
    text.chars().collect()
}

fn sig(lines: &[DiffLine]) -> String {
    lines
        .iter()
        .map(|l| {
            let prefix = match l.kind {
                DiffKind::Context => 'c',
                DiffKind::Add => 'a',
                DiffKind::Del => 'd',
            };
            format!("{prefix}{}", l.text)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn split_lines_handles_empty_trailing_newline_and_crlf() {
    assert_eq!(split_lines(""), Vec::<String>::new());
    assert_eq!(split_lines("a\nb\n"), vec!["a", "b"]);
    assert_eq!(split_lines("a\r\nb"), vec!["a", "b"]);
    assert_eq!(split_lines("a\rb\r"), vec!["a", "b"]);
    assert_eq!(split_lines("\n"), vec![""]);
}

#[test]
fn diff_sequence_produces_minimal_edit_script() {
    let a = chars_vec("ABCABBA");
    let b = chars_vec("CBABAC");
    let ops = diff_sequence(&a, &b);
    let edits = ops.iter().filter(|o| o.op != OpKind::Eq).count();
    assert_eq!(edits, 5); // classic Myers example: D = 5
}

#[test]
fn diff_sequence_orders_deletions_before_insertions() {
    let ops: Vec<OpKind> = diff_sequence(&["a", "x", "b"], &["a", "y", "b"])
        .into_iter()
        .map(|o| o.op)
        .collect();
    assert_eq!(ops, vec![OpKind::Eq, OpKind::Del, OpKind::Add, OpKind::Eq]);
}

#[test]
fn diff_sequence_handles_empty_sides() {
    let add: Vec<OpKind> = diff_sequence::<&str>(&[], &["a", "b"])
        .into_iter()
        .map(|o| o.op)
        .collect();
    assert_eq!(add, vec![OpKind::Add, OpKind::Add]);

    let del: Vec<OpKind> = diff_sequence(&["a"], &[])
        .into_iter()
        .map(|o| o.op)
        .collect();
    assert_eq!(del, vec![OpKind::Del]);

    assert!(diff_sequence::<&str>(&[], &[]).is_empty());
}

#[test]
fn diff_lines_detects_pure_insertions_with_line_numbers() {
    let lines = diff_lines("a\nb", "a\nnew\nb");
    assert_eq!(sig(&lines), "ca anew cb");
    assert_eq!(lines[1].old_no, None);
    assert_eq!(lines[1].new_no, Some(2));
    assert_eq!(lines[2].old_no, Some(2));
    assert_eq!(lines[2].new_no, Some(3));
}

#[test]
fn diff_lines_detects_deletions() {
    let lines = diff_lines("a\nb\nc", "a\nc");
    assert_eq!(sig(&lines), "ca db cc");
    assert_eq!(lines[1].old_no, Some(2));
    assert_eq!(lines[1].new_no, None);
}

#[test]
fn diff_lines_detects_replacements_and_counts_stats() {
    let lines = diff_lines("import a\nimport c", "import a\nimport b\nimport c2");
    assert_eq!(sig(&lines), "cimport a dimport c aimport b aimport c2");
    let stats = diff_stats(&lines);
    assert_eq!(stats.added, 2);
    assert_eq!(stats.removed, 1);
}

#[test]
fn diff_lines_keeps_unchanged_middles_as_context() {
    let lines = diff_lines("1\n2\n3\n4\n5", "1\nX\n3\n4\nY");
    assert_eq!(sig(&lines), "c1 d2 aX c3 c4 d5 aY");
}

fn twenty_lines() -> String {
    (1..=20)
        .map(|i| format!("line{i}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn to_hunks_returns_empty_for_identical_text() {
    let old = twenty_lines();
    assert!(to_hunks(&diff_lines(&old, &old), 3).is_empty());
}

#[test]
fn to_hunks_keeps_three_context_lines_and_reports_ranges() {
    let old = twenty_lines();
    let next = old.replace("line10", "LINE10");
    let lines = diff_lines(&old, &next);
    let hunks = to_hunks(&lines, 3);
    assert_eq!(hunks.len(), 1);
    let h = &hunks[0];
    assert_eq!(
        (h.old_start, h.old_lines, h.new_start, h.new_lines),
        (7, 7, 7, 7)
    );
    assert_eq!(h.skipped_before, Some(6));
    assert_eq!(h.lines.first().map(|l| l.text.as_str()), Some("line7"));
    assert_eq!(h.lines.last().map(|l| l.text.as_str()), Some("line13"));
    assert_eq!(trailing_skipped(&lines, &hunks), 7);
}

#[test]
fn to_hunks_splits_distant_changes_and_merges_nearby_ones() {
    let old = twenty_lines();
    let far = old.replace("line2", "X").replace("line18", "Y");
    let far_hunks = to_hunks(&diff_lines(&old, &far), 3);
    assert_eq!(far_hunks.len(), 2);
    assert_eq!(far_hunks[1].skipped_before, Some(15 - 6));

    let near = old.replace("line5", "X").replace("line11", "Y");
    assert_eq!(to_hunks(&diff_lines(&old, &near), 3).len(), 1);
}

#[test]
fn to_hunks_clamps_context_at_boundaries_and_handles_pure_additions() {
    let hunks = to_hunks(&diff_lines("", "a\nb"), 3);
    assert_eq!(hunks.len(), 1);
    assert_eq!(
        (
            hunks[0].old_start,
            hunks[0].old_lines,
            hunks[0].new_start,
            hunks[0].new_lines,
            hunks[0].skipped_before
        ),
        (0, 0, 1, 2, Some(0))
    );
}

#[test]
fn word_diff_marks_only_the_changed_word() {
    let wd = word_diff("let value = 1;", "let value = 2;").expect("expected word diff");
    assert_eq!(wd.old, vec![(12, 13)]);
    assert_eq!(wd.new, vec![(12, 13)]);
}

#[test]
fn word_diff_gives_up_on_unrelated_lines() {
    assert!(word_diff("alpha beta gamma", "totally different text").is_none());
}

#[test]
fn word_diff_gives_up_over_max_length_and_empty_lines() {
    let long_a = "a".repeat(1001);
    let long_b = format!("{}b", "a".repeat(1000));
    assert!(word_diff(&long_a, &long_b).is_none());
    assert!(word_diff("", "").is_none());
    assert!(word_diff("   ", "   ").is_none());
}

#[test]
fn word_diff_cyrillic_and_emoji_stay_on_utf8_boundaries() {
    let old = "привет мир 🚀 launch";
    let new = "привет дом 🎉 launch";
    let wd = word_diff(old, new).expect("expected word diff for unicode");
    for (s, e) in &wd.old {
        assert!(old.is_char_boundary(*s) && old.is_char_boundary(*e));
    }
    for (s, e) in &wd.new {
        assert!(new.is_char_boundary(*s) && new.is_char_boundary(*e));
    }
    let old_marked: Vec<&str> = wd.old.iter().map(|&(s, e)| &old[s..e]).collect();
    let new_marked: Vec<&str> = wd.new.iter().map(|&(s, e)| &new[s..e]).collect();
    // ASCII \w splits Cyrillic into single-char tokens, so the shared 'м' in
    // "мир"/"дом" matches and only "ир"/"до" (plus the emojis) are marked.
    assert_eq!(old_marked, vec!["ир", "🚀"]);
    assert_eq!(new_marked, vec!["до", "🎉"]);

    // ASCII \w means Cyrillic letters are single-char tokens, not grouped words:
    let a = "тест а";
    let b = "тест б";
    let wd2 = word_diff(a, b).expect("partial cyrillic change");
    assert_eq!(&a[wd2.old[0].0..wd2.old[0].1], "а");
    assert_eq!(&b[wd2.new[0].0..wd2.new[0].1], "б");
}

#[test]
fn pair_changed_lines_pairs_ith_del_with_ith_add() {
    let lines = diff_lines("a\nb\nc", "A\nB\nc");
    let pairs = pair_changed_lines(&lines);
    assert_eq!(pairs[0], Some(2));
    assert_eq!(lines[2].text, "A");
    assert_eq!(pairs[3], Some(1));
    assert_eq!(lines[1].text, "b");
    assert_eq!(pairs[4], None);
}

#[test]
fn max_edit_distance_falls_back_to_replace_all_on_5000_different_lines() {
    assert_eq!(MAX_EDIT_DISTANCE, 2000);
    let old = (0..5000)
        .map(|i| format!("old_line_{i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let new = (0..5000)
        .map(|i| format!("new_line_{i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let start = Instant::now();
    let lines = diff_lines(&old, &new);
    let elapsed = start.elapsed();

    assert_eq!(lines.len(), 10_000);
    assert!(lines[..5000].iter().all(|l| l.kind == DiffKind::Del));
    assert!(lines[5000..].iter().all(|l| l.kind == DiffKind::Add));
    assert!(
        elapsed.as_millis() < 200,
        "5000-line diff took {}ms (expected < 200ms)",
        elapsed.as_millis()
    );
}
