use super::prompt_history::{
    HistoryNavState, MAX_HISTORY, can_step_history_down, can_step_history_up, push_prompt_history,
    step_history_down, step_history_up,
};

#[test]
fn rewinds_on_up_saves_unsent_draft_and_restores_on_down_past_end() {
    let history = vec!["first".to_owned(), "second".to_owned()];
    let mut nav = HistoryNavState::default();

    let (t1, n1) = step_history_up(&history, &nav, "wip").unwrap();
    assert_eq!(t1, "second");
    nav = n1;

    let (t2, n2) = step_history_up(&history, &nav, &t1).unwrap();
    assert_eq!(t2, "first");
    nav = n2;

    // Clamps at oldest entry
    let (t3, n3) = step_history_up(&history, &nav, &t2).unwrap();
    assert_eq!(t3, "first");
    nav = n3;

    let (d1, n4) = step_history_down(&history, &nav).unwrap();
    assert_eq!(d1, "second");
    nav = n4;

    let (d2, n5) = step_history_down(&history, &nav).unwrap();
    assert_eq!(d2, "wip");
    assert_eq!(n5.index, None);
}

#[test]
fn returns_none_on_empty_history() {
    assert_eq!(
        step_history_up(&[], &HistoryNavState::default(), ""),
        None
    );
    assert_eq!(step_history_down(&[], &HistoryNavState::default()), None);
}

#[test]
fn push_trims_deduplicates_consecutive_and_caps() {
    let mut h = Vec::new();
    push_prompt_history(&mut h, "   ");
    assert!(h.is_empty());

    push_prompt_history(&mut h, "  hello  ");
    push_prompt_history(&mut h, "hello");
    assert_eq!(h, vec!["hello"]);

    for i in 0..MAX_HISTORY + 10 {
        push_prompt_history(&mut h, &format!("msg-{i}"));
    }
    assert_eq!(h.len(), MAX_HISTORY);
    assert_eq!(h.last().unwrap(), &format!("msg-{}", MAX_HISTORY + 9));
}

#[test]
fn caret_checks_respect_start_and_end_positions() {
    let idle = HistoryNavState::default();
    assert!(can_step_history_up("", 0, 0, &idle));
    assert!(can_step_history_up("привет", 0, 0, &idle));
    assert!(!can_step_history_up("привет", 2, 2, &idle));
    assert!(!can_step_history_down("привет", 6, 6, &idle));

    let active = HistoryNavState {
        index: Some(0),
        draft: String::new(),
    };
    let s = "hello 😀";
    assert!(can_step_history_down(s, s.len(), s.len(), &active));
    assert!(can_step_history_down(s, 0, 0, &active));
    assert!(!can_step_history_down(s, 3, 3, &active));
}
