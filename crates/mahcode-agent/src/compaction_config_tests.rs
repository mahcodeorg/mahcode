use super::{CompactionSettings, CompactionSettingsError};

#[test]
fn parses_model_limit_and_custom_prompt() {
    let settings = CompactionSettings::parse(
        "---\nmodel: provider/compact-model\ncontext_limit: 250000\n---\nKeep the latest work.\n",
    )
    .unwrap();
    assert_eq!(settings.model.as_deref(), Some("provider/compact-model"));
    assert_eq!(settings.context_limit, Some(250_000));
    assert_eq!(settings.prompt.as_deref(), Some("Keep the latest work."));
}

#[test]
fn empty_limit_and_prompt_use_defaults() {
    let settings = CompactionSettings::parse("---\ncontext_limit: \"\"\n---\n \n").unwrap();
    assert_eq!(settings, CompactionSettings::default());
}

#[test]
fn empty_frontmatter_allows_prompt_only_configuration() {
    let settings =
        CompactionSettings::parse("---\n---\nKeep only the durable project state.\n").unwrap();
    assert_eq!(
        settings,
        CompactionSettings {
            prompt: Some("Keep only the durable project state.".into()),
            ..CompactionSettings::default()
        }
    );
}

#[test]
fn rejects_invalid_or_unknown_settings() {
    for source in [
        "---\ncontext_limit: 0\n---\n",
        "---\ncontext_limit: many\n---\n",
        "---\nother: true\n---\n",
        "context_limit: 100\n",
    ] {
        assert!(matches!(
            CompactionSettings::parse(source),
            Err(CompactionSettingsError::Invalid(_))
        ));
    }
}

#[test]
fn missing_file_uses_defaults() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        CompactionSettings::load(dir.path()).unwrap(),
        CompactionSettings::default()
    );
}

#[test]
fn parses_crlf_frontmatter_and_empty_crlf_frontmatter() {
    let settings = CompactionSettings::parse(
        "---\r\nmodel: provider/compact-model\r\ncontext_limit: 120000\r\n---\r\nKeep state.\r\n",
    )
    .unwrap();
    assert_eq!(settings.model.as_deref(), Some("provider/compact-model"));
    assert_eq!(settings.context_limit, Some(120_000));
    assert_eq!(settings.prompt.as_deref(), Some("Keep state."));

    let empty = CompactionSettings::parse("---\r\n---\r\nPrompt only.\r\n").unwrap();
    assert_eq!(empty.prompt.as_deref(), Some("Prompt only."));
}
