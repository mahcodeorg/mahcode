use super::{DEFAULT_WATCHDOG_PROMPT, WatchdogSettings, WatchdogSettingsError};

#[test]
fn parses_frequency_context_model_and_prompt() {
    let settings = WatchdogSettings::parse(
        "---\nfrequency: 600\ncontext_messages: 12\nmodel: openai/gpt-4.1\n---\nReview drift.",
    )
    .unwrap();
    assert_eq!(settings.frequency, Some(600));
    assert_eq!(settings.context_messages, 12);
    assert_eq!(settings.model.as_deref(), Some("openai/gpt-4.1"));
    assert_eq!(settings.prompt, "Review drift.");
    assert!(settings.enabled);
}

#[test]
fn parses_explicit_disabled_setting() {
    let settings = WatchdogSettings::parse(
        "---\nenabled: false\ncontext_messages: 8\n---\nKeep the custom policy.",
    )
    .unwrap();
    assert!(!settings.enabled);
    assert_eq!(settings.context_messages, 8);
}

#[test]
fn missing_frequency_means_stop_only_and_uses_defaults() {
    let settings = WatchdogSettings::parse("---\n---\n").unwrap();
    assert_eq!(settings, WatchdogSettings::default());
    assert_eq!(settings.prompt, DEFAULT_WATCHDOG_PROMPT);
}

#[test]
fn body_only_policy_uses_frontmatter_defaults() {
    let settings = WatchdogSettings::parse("Watch for drift and report only when useful.").unwrap();
    assert_eq!(settings.context_messages, 20);
    assert_eq!(settings.frequency, None);
    assert_eq!(settings.model, None);
    assert_eq!(settings.prompt, "Watch for drift and report only when useful.");
}

#[test]
fn rejects_zero_frequency_and_empty_model() {
    assert!(matches!(
        WatchdogSettings::parse("---\nfrequency: 0\n---\nDo stuff"),
        Err(WatchdogSettingsError::Invalid(_))
    ));
    assert!(matches!(
        WatchdogSettings::parse("---\nmodel: '  '\n---\nDo stuff"),
        Err(WatchdogSettingsError::Invalid(_))
    ));
}

#[test]
fn empty_frequency_means_stop_only_and_prompt_explains_modes_and_tools() {
    let settings = WatchdogSettings::parse("---\nfrequency: ''\n---\nUse restraint.").unwrap();
    assert_eq!(settings.frequency, None);
    let prompt = settings.system_prompt(super::WatchdogMode::ReactingToStop, "root idle");
    assert!(prompt.contains("reacting_to_stop"));
    assert!(prompt.contains("pending question"));
    assert!(prompt.contains("`send_message` queues a deferred follow-up"));
    assert!(prompt.contains("`steer_message` intentionally interrupts"));
    assert!(prompt.contains("After a manual user interrupt, leave the session alone."));
}

#[test]
fn file_presence_controls_enabled_state() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(WatchdogSettings::load(dir.path()).unwrap(), None);
    std::fs::create_dir(dir.path().join(".mc")).unwrap();
    std::fs::write(dir.path().join(".mc/watchdog.md"), "---\n---\nwatch").unwrap();
    assert!(WatchdogSettings::load(dir.path()).unwrap().is_some());
}

#[test]
fn enabling_missing_watchdog_creates_template_with_frequency_commented_out() {
    let dir = tempfile::tempdir().unwrap();
    WatchdogSettings::set_enabled(dir.path(), true).unwrap();
    let content = std::fs::read_to_string(dir.path().join(".mc/watchdog.md")).unwrap();
    assert!(content.contains("enabled: true"));
    assert!(content.contains("context_messages: 20"));
    assert!(content.contains("# frequency: 600"));
    assert!(!content.lines().any(|line| line.starts_with("frequency:")));
    assert!(content.contains(DEFAULT_WATCHDOG_PROMPT));
    assert!(WatchdogSettings::load(dir.path()).unwrap().unwrap().enabled);
}

#[test]
fn toggling_enabled_preserves_custom_prompt_settings_and_comments() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join(".mc/watchdog.md");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    std::fs::write(
        &config,
        "---\n# project policy\nenabled: true # keep this note\nfrequency: 300\ncontext_messages: 9\nmodel: test/model\n---\nCustom policy must survive.\n",
    )
    .unwrap();

    WatchdogSettings::set_enabled(dir.path(), false).unwrap();
    let disabled = std::fs::read_to_string(&config).unwrap();
    assert!(disabled.contains("# project policy"));
    assert!(disabled.contains("enabled: false # keep this note"));
    assert!(disabled.contains("frequency: 300"));
    assert!(disabled.contains("context_messages: 9"));
    assert!(disabled.contains("model: test/model"));
    assert!(disabled.ends_with("Custom policy must survive.\n"));
    assert!(!WatchdogSettings::load(dir.path()).unwrap().unwrap().enabled);

    WatchdogSettings::set_enabled(dir.path(), true).unwrap();
    let enabled = std::fs::read_to_string(&config).unwrap();
    assert!(enabled.contains("enabled: true # keep this note"));
    assert!(enabled.ends_with("Custom policy must survive.\n"));
    assert!(WatchdogSettings::load(dir.path()).unwrap().unwrap().enabled);
}

#[test]
fn disabling_missing_watchdog_does_not_create_config() {
    let dir = tempfile::tempdir().unwrap();
    WatchdogSettings::set_enabled(dir.path(), false).unwrap();
    assert_eq!(WatchdogSettings::load(dir.path()).unwrap(), None);
    assert!(!dir.path().join(".mc").exists());
}

#[test]
fn parses_and_toggles_crlf_frontmatter() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join(".mc/watchdog.md");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    std::fs::write(
        &config,
        "---\r\nenabled: true\r\ncontext_messages: 7\r\n---\r\nWatch carefully.\r\n",
    )
    .unwrap();

    let loaded = WatchdogSettings::load(dir.path()).unwrap().unwrap();
    assert!(loaded.enabled);
    assert_eq!(loaded.context_messages, 7);
    assert_eq!(loaded.prompt, "Watch carefully.");

    WatchdogSettings::set_enabled(dir.path(), false).unwrap();
    let disabled = WatchdogSettings::load(dir.path()).unwrap().unwrap();
    assert!(!disabled.enabled);
    assert_eq!(disabled.prompt, "Watch carefully.");
}
