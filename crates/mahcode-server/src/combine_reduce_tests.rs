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

#[test]
fn every_job_source_is_listed_by_title_and_date() {
    let sources = [
        ("Auth".to_string(), "2026-01-01T10:00:00Z".to_string()),
        (
            "Auth follow-up".to_string(),
            "2026-01-01T12:00:00Z".to_string(),
        ),
        ("Untitled".to_string(), "2026-01-02T00:00:00Z".to_string()),
        ("Untitled".to_string(), "2026-01-02T01:00:00Z".to_string()),
    ];
    let text = "Facts about Auth\n\n## Source Sessions Index\n- Auth follow-up (2026-01-01)\n- Untitled (2026-01-02)";
    let listed = list_sources(text, &sources);
    assert_eq!(listed.matches("- Auth (2026-01-01)").count(), 1);
    assert_eq!(listed.matches("Auth follow-up").count(), 1);
    assert_eq!(listed.matches("- Untitled (2026-01-02)").count(), 2);
    assert_eq!(list_sources(&listed, &sources), listed);
    assert!(
        list_sources("Facts", &sources[..1])
            .ends_with("**Source Sessions Index**\n- Auth (2026-01-01)")
    );
}
