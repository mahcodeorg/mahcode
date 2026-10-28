use super::{active_skill_mention, skill_name_is_safe};

#[test]
fn finds_token_at_cursor_and_preserves_surrounding_text_offsets() {
    let text = "try @code-review please";
    let mention = active_skill_mention(text, 14).unwrap();
    assert_eq!(mention.query, "code-review");
    assert_eq!(&text[mention.start..mention.end], "@code-review");
}

#[test]
fn allows_an_empty_token_and_excludes_email_addresses() {
    assert_eq!(active_skill_mention("use @ here", 5).unwrap().query, "");
    assert!(active_skill_mention("mail a@b.com", 8).is_none());
}

#[test]
fn name_fallback_rejects_path_syntax() {
    assert!(skill_name_is_safe("code-review"));
    assert!(!skill_name_is_safe("../outside"));
}
