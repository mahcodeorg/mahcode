use super::answer::{compose_answer, initial_selected, toggle_option};
use crate::model::wire::QuestionOption;

fn opt(label: &str, recommended: bool) -> QuestionOption {
    QuestionOption {
        label: label.to_owned(),
        description: String::new(),
        recommended,
    }
}

#[test]
fn compose_selected_only() {
    let options = vec![opt("Alpha", false), opt("Beta", true)];
    assert_eq!(
        compose_answer(&options, &[1], "   "),
        "Selected options:\n- Beta"
    );
    assert_eq!(
        compose_answer(&options, &[0, 1], ""),
        "Selected options:\n- Alpha\n- Beta"
    );
}

#[test]
fn compose_free_text_only() {
    let options = vec![opt("Alpha", false)];
    assert_eq!(
        compose_answer(&options, &[], "  custom reply \n"),
        "Free-text answer:\ncustom reply"
    );
}

#[test]
fn compose_both_selected_and_free_text() {
    let options = vec![opt("Alpha", false), opt("Beta", true)];
    assert_eq!(
        compose_answer(&options, &[0, 1], "  with details "),
        "Selected options:\n- Alpha\n- Beta\n\nFree-text answer:\nwith details"
    );
}

#[test]
fn compose_empty_and_out_of_bounds() {
    let options = vec![opt("Alpha", false)];
    assert_eq!(compose_answer(&options, &[99], "   "), "");
}

#[test]
fn initial_and_toggle_single_and_multi() {
    let options = vec![opt("A", false), opt("B", true), opt("C", true)];
    assert_eq!(initial_selected(&options, false), vec![1]);
    assert_eq!(initial_selected(&options, true), vec![1, 2]);

    let mut single = vec![1];
    toggle_option(&mut single, 1, false);
    assert!(single.is_empty());
    toggle_option(&mut single, 2, false);
    assert_eq!(single, vec![2]);
    toggle_option(&mut single, 0, false);
    assert_eq!(single, vec![0]);

    let mut multi = vec![2];
    toggle_option(&mut multi, 0, true);
    assert_eq!(multi, vec![0, 2]);
    toggle_option(&mut multi, 2, true);
    assert_eq!(multi, vec![0]);
}
