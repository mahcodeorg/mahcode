//! Pure tests for the combine index carry-over and synthesis grouping.

use super::*;

const OLD: &str =
    "Facts\n\n**Source Sessions Index**\n- Auth work (2026-01-01)\n- Billing (2026-01-02)\n";

#[test]
fn lost_index_entries_are_appended_and_present_ones_are_not_duplicated() {
    let new = "# Briefing\n\n## Source Sessions Index\n- **Auth work** — 2026-01-01\n- Search (2026-02-01)\n\n## Notes\n- unrelated";
    let merged = carry_over_index(new, &[OLD]);
    assert_eq!(merged.matches("Auth work").count(), 1);
    assert_eq!(merged.matches("Billing (2026-01-02)").count(), 1);
    let billing = merged.find("Billing").unwrap();
    assert!(billing < merged.find("## Notes").unwrap());
    assert_eq!(carry_over_index(&merged, &[OLD]), merged);
}

#[test]
fn a_missing_index_is_added() {
    let merged = carry_over_index("Just facts", &[OLD, OLD]);
    assert!(merged.contains("**Source Sessions Index**"));
    assert_eq!(merged.matches("Auth work").count(), 1);
    assert_eq!(carry_over_index("Just facts", &["no index"]), "Just facts");
}

#[test]
fn grouping_keeps_order_and_never_splits_a_summary() {
    let item = |name: &str, len: usize| (name.to_string(), "d".to_string(), "x".repeat(len));
    let groups = group_by_size(
        vec![item("a", 60), item("b", 30), item("c", 200), item("d", 10)],
        100,
    );
    let names: Vec<Vec<&str>> = groups
        .iter()
        .map(|g| g.iter().map(|s| s.0.as_str()).collect())
        .collect();
    assert_eq!(names, vec![vec!["a", "b"], vec!["c"], vec!["d"]]);
}
