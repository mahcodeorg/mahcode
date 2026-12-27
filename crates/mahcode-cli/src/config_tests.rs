//! Unit tests for `config` — hierarchical TOML configuration loading.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `config.rs`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use super::*;

// Serializes HOME mutations so parallel test threads cannot race on the
// process-global environment while `load_config` reads `std::env::home_dir()`.
static HOME_MUTEX: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Run `f` with `HOME` temporarily pointing at `tmp`, restoring it afterward.
/// On Windows, also clears `APPDATA` so `config_dir_or_account()` resolves to
/// `HOME/.config/mahcode` instead of the real roaming profile.
fn with_home(tmp: &Path, f: impl FnOnce()) {
    struct EnvGuard {
        home: Option<std::ffi::OsString>,
        #[cfg(windows)]
        appdata: Option<std::ffi::OsString>,
    }
    impl Drop for EnvGuard {
        fn drop(&mut self) {
            match self.home.take() {
                Some(value) => unsafe { env::set_var("HOME", value) },
                None => unsafe { env::remove_var("HOME") },
            }
            #[cfg(windows)]
            match self.appdata.take() {
                Some(value) => unsafe { env::set_var("APPDATA", value) },
                None => unsafe { env::remove_var("APPDATA") },
            }
        }
    }

    let _guard = HOME_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let _env_guard = EnvGuard {
        home: env::var_os("HOME"),
        #[cfg(windows)]
        appdata: env::var_os("APPDATA"),
    };
    unsafe {
        env::set_var("HOME", tmp);
        #[cfg(windows)]
        env::remove_var("APPDATA");
    }
    f();
}

fn write_toml(dir: &Path, name: &str, contents: &str) -> PathBuf {
    fs::create_dir_all(dir).expect("temp directory created");
    let path = dir.join(name);
    fs::write(&path, contents).expect("temp TOML file written");
    path
}

fn temp_dir(suffix: &str) -> PathBuf {
    env::temp_dir().join(format!(
        "mahcode-cli-config-test-{}-{}",
        std::process::id(),
        suffix
    ))
}

#[test]
fn defaults_when_no_config_files_exist() {
    let project = temp_dir("no-files");
    let home = temp_dir("no-files-home");
    let _ = fs::remove_dir_all(&project);
    let _ = fs::remove_dir_all(&home);
    fs::create_dir_all(&home).expect("isolated home directory created");
    with_home(&home, || {
        let config = load_config(None, Some(&project)).expect("load succeeds with no files");
        assert_eq!(config.server_port(), 4040);
        assert_eq!(config.server_host(), "127.0.0.1");
        assert_eq!(config.max_provider_retries(), 10);
        assert_eq!(config.default_model, None);
        assert!(config.models.is_empty());
        assert_eq!(config.default_agent.as_deref(), None);
        assert_eq!(config.wirellm_url.as_deref(), None);
        assert!(config.wirellm_key.is_none());
        assert!(config.provider.is_none());
    });
    let _ = fs::remove_dir_all(home);
}

#[test]
fn older_model_config_without_context_window_remains_valid() {
    let config: MahcodeConfig =
        toml::from_str("[models.\"custom/model\"]\nname = \"Custom model\"\n")
            .expect("model config without optional metadata remains valid");
    assert_eq!(
        config.models["custom/model"].name.as_deref(),
        Some("Custom model")
    );
    assert_eq!(config.models["custom/model"].context_window_tokens, None);
}

#[test]
fn spawned_model_config_replaces_child_catalog_without_serializing_secrets() {
    let source = MahcodeConfig {
        default_model: Some("wirellm/main".to_string()),
        models: [(
            "wirellm/main".to_string(),
            ConfiguredModel {
                name: Some("Main".to_string()),
                context_window_tokens: Some(250_000),
                vision: None,
            },
        )]
        .into(),
        wirellm_key: Some("private-key".to_string()),
        max_provider_retries: Some(3),
        ..Default::default()
    };

    let serialized = serialize_spawned_model_config(&source).expect("model config serializes");
    assert!(serialized.contains("wirellm/main"));
    assert!(!serialized.contains("private-key"));

    let mut child = MahcodeConfig {
        default_model: Some("stale/model".to_string()),
        models: [(
            "stale/model".to_string(),
            ConfiguredModel {
                name: None,
                context_window_tokens: None,
                vision: None,
            },
        )]
        .into(),
        ..Default::default()
    };
    apply_spawned_model_config(&mut child, &serialized).expect("model config applies");

    assert_eq!(child.default_model.as_deref(), Some("wirellm/main"));
    assert_eq!(child.models, source.models);
    assert_eq!(
        child.models["wirellm/main"].context_window_tokens,
        Some(250_000)
    );
    assert_eq!(child.max_provider_retries(), 3);
    assert!(child.wirellm_key.is_none());
}

#[test]
fn global_config_overrides_defaults() {
    let tmp = temp_dir("global");
    let _ = fs::remove_dir_all(&tmp);
    write_toml(
        &tmp.join(".config/mahcode"),
        "config.toml",
        "default_model = \"anthropic/claude-3-sonnet\"\nserver_port = 9090\nmax_provider_retries = 0\n[models.\"anthropic/claude-3-sonnet\"]\nname = \"Claude 3 Sonnet\"\ncontext_window_tokens = 250000\n",
    );
    with_home(&tmp, || {
        let config = load_config(None, None).expect("global config loads");
        assert_eq!(
            config.default_model.as_deref(),
            Some("anthropic/claude-3-sonnet")
        );
        assert_eq!(config.server_port(), 9090);
        assert_eq!(config.max_provider_retries(), 0, "zero disables retries");
        assert_eq!(
            config.models["anthropic/claude-3-sonnet"].context_window_tokens,
            Some(250_000)
        );
        // Fields absent from the global file fall through to defaults.
        assert_eq!(config.server_host(), "127.0.0.1");
        assert_eq!(config.wirellm_url.as_deref(), None);
    });
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn project_config_overrides_global() {
    let tmp = temp_dir("project-overrides-global");
    let _ = fs::remove_dir_all(&tmp);
    write_toml(
        &tmp.join(".config/mahcode"),
        "config.toml",
        "server_port = 7000\nserver_host = \"0.0.0.0\"\nmax_provider_retries = 2\n",
    );
    let project = tmp.join("myproj");
    write_toml(
        &project.join(".mahcode"),
        "config.toml",
        "server_port = 8080\nwirellm_url = \"http://wirellm.local\"\nmax_provider_retries = 5\n",
    );
    with_home(&tmp, || {
        let config = load_config(None, Some(&project)).expect("merged config loads");
        // Project layer wins for overlapping keys.
        assert_eq!(config.server_port(), 8080);
        assert_eq!(config.wirellm_url.as_deref(), Some("http://wirellm.local"));
        // Non-overlapping global key falls through.
        assert_eq!(config.server_host(), "0.0.0.0");
        assert_eq!(config.max_provider_retries(), 5);
    });
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn custom_config_path_overrides_project() {
    let tmp = temp_dir("custom-overrides-project");
    let _ = fs::remove_dir_all(&tmp);
    let project = tmp.join("myproj");
    write_toml(
        &project.join(".mahcode"),
        "config.toml",
        "server_port = 8080\n",
    );
    let custom = tmp.join("custom.toml");
    write_toml(
        &tmp,
        "custom.toml",
        "server_port = 5000\ndefault_agent = \"oversight\"\n",
    );
    with_home(&tmp, || {
        let config = load_config(Some(&custom), Some(&project)).expect("merged config loads");
        assert_eq!(config.server_port(), 5000);
        assert_eq!(config.default_agent.as_deref(), Some("oversight"));
    });
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn missing_custom_config_path_is_error() {
    let tmp = temp_dir("missing-custom");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).expect("isolated home created");
    with_home(&tmp, || {
        let err = load_config(Some(Path::new("/no/such/mahcode/config.toml")), None).unwrap_err();
        assert!(matches!(err, CliError::Config(_)));
        assert!(err.to_string().contains("configuration file not found"));
    });
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn malformed_toml_is_error() {
    let tmp = temp_dir("malformed-toml");
    let _ = fs::remove_dir_all(&tmp);
    let bad = write_toml(&tmp, "bad.toml", "= not valid toml at all\n[[");
    with_home(&tmp, || {
        let err = load_config(Some(&bad), None).unwrap_err();
        assert!(matches!(err, CliError::Toml(_)));
    });
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn merge_from_keeps_unset_fields_from_earlier_layers() {
    let mut base = MahcodeConfig::default();
    let overlay = MahcodeConfig {
        default_model: Some("gemini/gemini-2.5".to_string()),
        models: [(
            "gemini/gemini-2.5".to_string(),
            ConfiguredModel {
                name: None,
                context_window_tokens: None,
                vision: None,
            },
        )]
        .into_iter()
        .collect(),
        ..MahcodeConfig::default()
    };
    base.merge_from(&overlay);
    assert_eq!(base.default_model.as_deref(), Some("gemini/gemini-2.5"));
    assert_eq!(base.server_port(), 4040); // unset in overlay, default preserved
    assert_eq!(base.server_host(), "127.0.0.1");
}

#[test]
fn server_port_and_host_helpers_respect_overrides() {
    let mut config = MahcodeConfig::default();
    assert_eq!(config.server_port(), 4040);
    assert_eq!(config.server_host(), "127.0.0.1");
    config.server_port = Some(3000);
    config.server_host = Some("localhost".to_string());
    assert_eq!(config.server_port(), 3000);
    assert_eq!(config.server_host(), "localhost");
}

#[test]
fn model_override_is_one_invocation_and_supports_discovered_opencode_ids() {
    let mut config = MahcodeConfig::default();
    assert!(config.apply_model_override(Some("openai/gpt-5")).is_err());
    assert_eq!(config.default_model, None);

    config.models.insert(
        "openai/gpt-5".to_string(),
        ConfiguredModel {
            name: Some("GPT-5".to_string()),
            context_window_tokens: None,
            vision: None,
        },
    );
    config.apply_model_override(Some("openai/gpt-5")).unwrap();
    assert_eq!(config.default_model, None);
    assert_eq!(config.selected_model(), Some("openai/gpt-5"));

    assert!(
        config
            .apply_model_override(Some("opencode/deepseek-v4.1-flash-free"))
            .is_err()
    );
    assert!(
        config
            .apply_model_override(Some("antigravity/gemini-4-argon-low"))
            .is_err()
    );

    config
        .apply_model_override(Some("opencode-free/deepseek-v4.1-flash-free"))
        .unwrap();
    assert_eq!(
        config.selected_model(),
        Some("opencode-free/deepseek-v4.1-flash-free")
    );
}

#[test]
fn configured_autodiscover_provider_allows_provider_model_ids() {
    let tmp = temp_dir("configured-providers");
    let _ = fs::remove_dir_all(&tmp);
    let custom = write_toml(
        &tmp,
        "custom.toml",
        r#"
wirellm_url = "http://127.0.0.1:8765/v1"
default_model = "opencode-free/deepseek-v4.1-flash-free"

[providers.opencode-free]
base_url = "http://127.0.0.1:8765/v1"
autoDiscover = true

[providers.wirellm]
autodiscover = true
"#,
    );
    with_home(&tmp, || {
        let mut config = load_config(Some(&custom), None).expect("config with providers loads");
        assert!(config.providers.contains_key("opencode-free"));
        assert!(config.providers["opencode-free"].autodiscover);
        config
            .apply_model_override(Some("wirellm/deepseek-v4.1-flash-free"))
            .expect("autodiscovered wirellm model override is accepted");
    });
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn browser_section_parses_and_defaults_to_none() {
    let config: MahcodeConfig = toml::from_str(
        r#"
[browser]
disabled_tools = ["javascript_tool"]
allow_domains = ["github.com", "*.example.org"]
deny_domains = ["bank.example.com"]
"#,
    )
    .expect("browser section parses");
    let browser = config.browser.expect("browser section present");
    assert_eq!(browser.disabled_tools, ["javascript_tool"]);
    assert_eq!(browser.allow_domains, ["github.com", "*.example.org"]);
    assert_eq!(browser.deny_domains, ["bank.example.com"]);

    let partial: MahcodeConfig = toml::from_str("[browser]\ndeny_domains = [\"x.com\"]\n").unwrap();
    let partial = partial.browser.unwrap();
    assert!(partial.disabled_tools.is_empty() && partial.allow_domains.is_empty());

    let absent: MahcodeConfig = toml::from_str("default_agent = \"build\"\n").unwrap();
    assert_eq!(absent.browser, None);
}

#[test]
fn browser_section_replaces_earlier_layers_and_reaches_spawned_daemons() {
    let mut base = MahcodeConfig::default();
    base.merge_from(&toml::from_str("[browser]\ndeny_domains = [\"a.com\"]\n").unwrap());
    base.merge_from(&toml::from_str("default_agent = \"build\"\n").unwrap());
    assert_eq!(base.browser.as_ref().unwrap().deny_domains, ["a.com"]);
    base.merge_from(&toml::from_str("[browser]\ndisabled_tools = [\"javascript_tool\"]\n").unwrap());
    let browser = base.browser.clone().unwrap();
    assert!(browser.deny_domains.is_empty(), "a later [browser] replaces the section");

    let serialized = serialize_spawned_model_config(&base).unwrap();
    let mut child = MahcodeConfig::default();
    apply_spawned_model_config(&mut child, &serialized).unwrap();
    assert_eq!(child.browser, Some(browser));
}

#[test]
fn project_browser_section_only_tightens_the_global_one() {
    let tmp = temp_dir("project-browser-tightens");
    let _ = fs::remove_dir_all(&tmp);
    write_toml(
        &tmp.join(".config/mahcode"),
        "config.toml",
        "[browser]\ndisabled_tools = [\"javascript_tool\"]\ndeny_domains = [\"bank.example.com\"]\n",
    );
    let project = tmp.join("myproj");
    write_toml(
        &project.join(".mahcode"),
        "config.toml",
        "[browser]\ndisabled_tools = []\ndeny_domains = [\"x.com\"]\nallow_domains = [\"localhost\"]\n",
    );
    with_home(&tmp, || {
        let config = load_config(None, Some(&project)).expect("merged config loads");
        let browser = config.browser.expect("browser section present");
        assert_eq!(browser.disabled_tools, ["javascript_tool"]);
        assert_eq!(browser.deny_domains, ["bank.example.com", "x.com"]);
        assert_eq!(browser.allow_domains, ["localhost"]);
    });
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn empty_config_resolves_to_kilo_default_and_explicit_config_wins() {
    let tmp = temp_dir("kilo-default-resolution");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).expect("temp dir created");

    with_home(&tmp, || {
        let mut empty = load_config(None, Some(&tmp)).expect("empty config loads");
        assert_eq!(
            empty.effective_default_model(),
            Some(mahcode_provider::model_catalog::KILO_DEFAULT_MODEL_ID)
        );
        assert_eq!(
            empty.selected_model(),
            Some(mahcode_provider::model_catalog::KILO_DEFAULT_MODEL_ID)
        );
        empty
            .apply_model_override(Some(mahcode_provider::model_catalog::KILO_FAST_MODEL_ID))
            .expect("built-in fast kilo model override is accepted");
        assert_eq!(
            empty.selected_model(),
            Some(mahcode_provider::model_catalog::KILO_FAST_MODEL_ID)
        );
        assert!(empty.apply_model_override(Some("codex/default")).is_err());
    });

    write_toml(
        &tmp.join(".config/mahcode"),
        "config.toml",
        "default_model = \"anthropic/claude-sonnet\"\n[models.\"anthropic/claude-sonnet\"]\nname = \"Claude Sonnet\"\n",
    );
    with_home(&tmp, || {
        let configured = load_config(None, Some(&tmp)).expect("explicit config loads");
        assert_eq!(
            configured.effective_default_model(),
            Some("anthropic/claude-sonnet")
        );
        assert_eq!(configured.selected_model(), Some("anthropic/claude-sonnet"));
    });

    let _ = fs::remove_dir_all(&tmp);
}
