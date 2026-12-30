use super::Steps;

#[test]
fn the_next_step_closes_the_one_before() {
    let mut steps = Steps::default();
    steps.heard("a", 1_000, true);
    assert!(steps.is_thinking("a"));
    steps.heard("a", 2_000, false);
    assert!(!steps.is_thinking("a"));
    assert_eq!(steps.duration_ms("a"), None);
    steps.heard("b", 9_000, true);
    assert_eq!(steps.duration_ms("a"), Some(8_000));
    assert_eq!(steps.open(), Some("b"));
}

#[test]
fn a_step_whose_end_was_not_seen_has_no_duration() {
    let mut steps = Steps::default();
    steps.heard("a", 1_000, true);
    steps.lose();
    steps.finish(5_000);
    assert_eq!(steps.duration_ms("a"), None);
    assert!(!steps.is_thinking("a"));
}
