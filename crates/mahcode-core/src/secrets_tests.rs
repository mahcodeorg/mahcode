use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use super::{SecretError, SecretSource, Secrets, secret_name_for_file_var};

fn vars(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

fn reader(files: &[(&str, &str)]) -> impl Fn(&Path) -> io::Result<String> {
    let map: BTreeMap<String, String> = files
        .iter()
        .map(|(p, c)| ((*p).to_string(), (*c).to_string()))
        .collect();
    move |path: &Path| {
        map.get(path.to_str().unwrap_or_default())
            .cloned()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
    }
}

#[test]
fn file_takes_precedence_over_env() {
    let secrets = Secrets::resolve(
        vars(&[
            ("MAHCODE_API_TOKEN", "from-env"),
            ("MAHCODE_API_TOKEN_FILE", "/run/secrets/token"),
        ]),
        reader(&[("/run/secrets/token", "from-file")]),
    )
    .expect("resolves");
    assert_eq!(secrets.get("MAHCODE_API_TOKEN"), Some("from-file"));
    assert_eq!(
        secrets.source("MAHCODE_API_TOKEN"),
        Some(SecretSource::File)
    );
}

#[test]
fn file_precedence_does_not_depend_on_variable_order() {
    let secrets = Secrets::resolve(
        vars(&[
            ("WIRELLM_API_KEY_FILE", "/k"),
            ("WIRELLM_API_KEY", "from-env"),
        ]),
        reader(&[("/k", "from-file")]),
    )
    .expect("resolves");
    assert_eq!(secrets.get("WIRELLM_API_KEY"), Some("from-file"));
}

#[test]
fn env_value_used_when_no_file_configured() {
    let secrets = Secrets::resolve(
        vars(&[("WIRELLM_API_KEY", "env-key"), ("PATH", "/bin")]),
        reader(&[]),
    )
    .expect("resolves");
    assert_eq!(secrets.get("WIRELLM_API_KEY"), Some("env-key"));
    assert_eq!(secrets.source("WIRELLM_API_KEY"), Some(SecretSource::Env));
    assert_eq!(
        secrets.get("PATH"),
        None,
        "non-secret vars are not captured"
    );
}

#[test]
fn trailing_whitespace_and_newlines_are_trimmed() {
    let secrets = Secrets::resolve(
        vars(&[("MAHCODE_API_TOKEN_FILE", "/t")]),
        reader(&[("/t", "abc123 \r\n\n\t")]),
    )
    .expect("resolves");
    assert_eq!(secrets.get("MAHCODE_API_TOKEN"), Some("abc123"));
}

#[test]
fn empty_file_is_an_error() {
    let error = Secrets::resolve(
        vars(&[("MAHCODE_API_TOKEN_FILE", "/t")]),
        reader(&[("/t", " \n\n")]),
    )
    .expect_err("empty file rejected");
    assert!(matches!(error, SecretError::Empty { .. }));
    assert!(error.to_string().contains("/t"));
}

#[test]
fn empty_path_is_an_error() {
    let error = Secrets::resolve(vars(&[("WIRELLM_API_KEY_FILE", "  ")]), reader(&[]))
        .expect_err("empty path rejected");
    assert_eq!(
        error,
        SecretError::EmptyPath {
            var: "WIRELLM_API_KEY_FILE".into()
        }
    );
}

#[test]
fn missing_file_error_names_path_but_not_secrets() {
    let error = Secrets::resolve(
        vars(&[
            ("MAHCODE_API_TOKEN", "super-secret-env-value"),
            ("MAHCODE_API_TOKEN_FILE", "/run/secrets/mahcode/api-token"),
            ("WIRELLM_API_KEY", "another-secret"),
        ]),
        reader(&[]),
    )
    .expect_err("missing file rejected");
    let message = error.to_string();
    assert!(
        message.contains("/run/secrets/mahcode/api-token"),
        "{message}"
    );
    assert!(message.contains("MAHCODE_API_TOKEN_FILE"), "{message}");
    assert!(!message.contains("super-secret-env-value"), "{message}");
    assert!(!message.contains("another-secret"), "{message}");
}

#[test]
fn generic_api_key_file_maps_to_api_key_name() {
    let secrets = Secrets::resolve(
        vars(&[
            ("OPENAI_API_KEY_FILE", "/o"),
            ("MY_GATEWAY_API_KEY_FILE", "/g"),
        ]),
        reader(&[("/o", "sk-openai\n"), ("/g", "gw-key\n")]),
    )
    .expect("resolves");
    assert_eq!(secrets.get("OPENAI_API_KEY"), Some("sk-openai"));
    assert_eq!(secrets.get("MY_GATEWAY_API_KEY"), Some("gw-key"));
    assert_eq!(
        secret_name_for_file_var("ANTHROPIC_API_KEY_FILE").as_deref(),
        Some("ANTHROPIC_API_KEY")
    );
}

#[test]
fn non_secret_file_vars_are_ignored() {
    // `CONFIG_FILE` is not credential-shaped, so it is never read.
    assert_eq!(secret_name_for_file_var("CONFIG_FILE"), None);
    assert_eq!(secret_name_for_file_var("_FILE"), None);
    let secrets = Secrets::resolve(vars(&[("CONFIG_FILE", "/nope")]), reader(&[]))
        .expect("ignored, no read attempted");
    assert_eq!(secrets.names().count(), 0);
}

#[test]
fn debug_output_never_contains_values() {
    let secrets = Secrets::resolve(vars(&[("MAHCODE_API_TOKEN", "hunter2-token")]), reader(&[]))
        .expect("resolves");
    let debug = format!("{secrets:?}");
    assert!(debug.contains("MAHCODE_API_TOKEN"));
    assert!(!debug.contains("hunter2-token"));
}
