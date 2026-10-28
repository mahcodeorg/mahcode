use super::app_tests::{char_key, down, enter, esc, up, ws_sender};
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
    assert_eq!(app.input.cursor, "please @review ".len());
}

#[test]
fn enter_selects_the_first_highlighted_skill_and_adds_a_trailing_space() {
    let mut app = App::new();
    app.set_available_skills(vec![
        SkillSuggestion {
            name: "izeta".into(),
            description: "Isolate a behavior".into(),
            source_dir: "/skills/isolate".into(),
        },
        SkillSuggestion {
            name: "issue-implementation".into(),
            description: "Implement an issue".into(),
            source_dir: "/skills/issue-implementation".into(),
        },
    ]);
    for ch in "@i".chars() {
        app.handle_key_event(char_key(ch), &ws_sender());
    }

    assert_eq!(app.skill_suggestions.selected, 0);
    assert_eq!(
        app.skill_suggestions.matches[0].name,
        "issue-implementation"
    );
    app.handle_key_event(enter(), &ws_sender());

    assert_eq!(app.input.buffer, "@issue-implementation ");
    assert_eq!(app.input.cursor, app.input.buffer.len());
    assert!(!app.input.buffer.contains("/skills/"));
    assert!(!app.input.buffer.contains("Implement an issue"));
    assert!(app.transcript.items().is_empty());
}

#[test]
fn down_and_up_navigate_all_matches_beyond_the_visible_five() {
    let mut app = App::new();
    app.set_available_skills(
        (0..8)
            .map(|index| SkillSuggestion {
                name: format!("skill-{index}"),
                description: format!("Skill {index}"),
                source_dir: format!("/skills/skill-{index}").into(),
            })
            .collect(),
    );
    app.handle_key_event(char_key('@'), &ws_sender());

    for _ in 0..6 {
        app.handle_key_event(down(), &ws_sender());
    }
    assert_eq!(app.skill_suggestions.matches.len(), 8);
    assert_eq!(app.skill_suggestions.selected, 6);

    app.handle_key_event(up(), &ws_sender());
    assert_eq!(app.skill_suggestions.selected, 5);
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
