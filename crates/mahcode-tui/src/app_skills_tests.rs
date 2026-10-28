use super::app_tests::{char_key, enter, esc, ws_sender};
use crate::{App, SkillSuggestion};
fn app_with_skill() -> App {
    let mut app = App::new();
    app.set_available_skills(vec![SkillSuggestion {
        name: "review".into(),
        description: "Review code".into(),
        source_dir: "/workspace/.mc/skills/review".into(),
    }]);
    app
}

#[test]
fn selecting_a_skill_replaces_only_the_token_and_enter_does_not_submit() {
    let mut app = app_with_skill();
    for ch in "please @rev this".chars() {
        app.handle_key_event(char_key(ch), &ws_sender());
    }
    app.input.cursor = "please @rev".len();
    app.set_available_skills(app.available_skills.clone());
    app.handle_key_event(enter(), &ws_sender());

    assert_eq!(app.input.buffer, "please @review this");
    assert!(!app.input.buffer.contains("/workspace/.mc/skills/review"));
    assert!(!app.input.buffer.contains("Review code"));
    assert!(app.transcript.items().is_empty());
    assert_eq!(app.input.cursor, "please @review".len());
}

#[test]
fn escape_dismisses_skill_suggestions_without_deleting_draft() {
    let mut app = app_with_skill();
    for ch in "@rev".chars() {
        app.handle_key_event(char_key(ch), &ws_sender());
    }
    assert!(app.skill_suggestions.active);
    app.handle_key_event(esc(), &ws_sender());
    assert_eq!(app.input.buffer, "@rev");
    assert!(!app.skill_suggestions.active);
}
