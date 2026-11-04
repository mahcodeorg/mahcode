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
