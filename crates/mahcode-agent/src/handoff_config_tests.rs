use super::*;
use tempfile::TempDir;

#[test]
fn missing_handoff_file_returns_defaults() {
    let dir = TempDir::new().unwrap();
    let settings = HandoffSettings::load(dir.path()).unwrap();
    assert_eq!(settings, HandoffSettings::default());
}

#[test]
fn plain_markdown_body_is_used_as_prompt() {
    let dir = TempDir::new().unwrap();
    std::fs::create_dir_all(dir.path().join(".mc")).unwrap();
    std::fs::write(
        dir.path().join(".mc/handoff.md"),
        "# Custom Handoff\nSummarize bugs and next steps.\n",
    )
    .unwrap();

    let settings = HandoffSettings::load(dir.path()).unwrap();
    assert_eq!(settings.model, None);
    assert_eq!(
        settings.prompt.as_deref(),
        Some("# Custom Handoff\nSummarize bugs and next steps.")
    );
}

#[test]
fn frontmatter_and_body_are_both_parsed() {
    let settings = HandoffSettings::parse(
        "---\nmodel: opencode-go/glm-5.3-flash#high\n---\nWrite a concise handoff.\n",
    )
    .unwrap();
    assert_eq!(
        settings.model.as_deref(),
        Some("opencode-go/glm-5.3-flash#high")
    );
    assert_eq!(settings.prompt.as_deref(), Some("Write a concise handoff."));
}

#[test]
fn empty_model_in_frontmatter_is_rejected() {
    let err = HandoffSettings::parse("---\nmodel: \"   \"\n---\nBody\n").unwrap_err();
    assert!(err.to_string().contains("non-empty model ID"));
}

#[test]
fn crlf_frontmatter_without_trailing_newline_is_parsed() {
    let settings =
        HandoffSettings::parse("---\r\nmodel: provider/handoff-model\r\n---").unwrap();
    assert_eq!(settings.model.as_deref(), Some("provider/handoff-model"));
    assert_eq!(settings.prompt, None);

    let mixed =
        HandoffSettings::parse("---\r\nmodel: provider/mixed-model\n---\r\nMixed body.\n").unwrap();
    assert_eq!(mixed.model.as_deref(), Some("provider/mixed-model"));
    assert_eq!(mixed.prompt.as_deref(), Some("Mixed body."));
}
