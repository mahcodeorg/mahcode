//! Unit tests for daemon.env parsing, merging and rendering.

use super::*;

fn entries(pairs: &[(&str, &str)]) -> Entries {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[test]
fn parse_handles_comments_export_and_quotes() {
    let text = "# comment\n\nexport PORT=4041\nHOST='127.0.0.1'\nMAHCODE_ALLOWED_ORIGINS=\"a b\"\nbad line\n1X=nope\nPORT=4042\n";
    let parsed = parse(text);
    assert_eq!(
        parsed,
        entries(&[
            ("PORT", "4042"),
            ("HOST", "127.0.0.1"),
            ("MAHCODE_ALLOWED_ORIGINS", "a b")
        ])
    );
}

#[test]
fn merge_precedence_is_process_then_daemon_env_then_local_env() {
    let existing = entries(&[
        ("PORT", "5000"),
        ("CUSTOM", "kept"),
        ("MAHCODE_DATA_DIR", "/d"),
    ]);
    let local = entries(&[
        ("PORT", "6000"),
        ("MAHCODE_ALLOWED_ORIGINS", "mahcode-app://app"),
        ("MAHCODE_DATA_DIR", "/local"),
        ("IMAGE_REPO", "not-daemon"),
    ]);
    let process = |k: &str| (k == "PORT").then(|| "4040".to_string());
    let (merged, sources) = merge(&process, &existing, &local);
    assert_eq!(get(&merged, "PORT"), Some("4040"));
    assert_eq!(get(&merged, "MAHCODE_DATA_DIR"), Some("/d"));
    assert_eq!(
        get(&merged, "MAHCODE_ALLOWED_ORIGINS"),
        Some("mahcode-app://app")
    );
    assert_eq!(get(&merged, "CUSTOM"), Some("kept"));
    assert_eq!(
        get(&merged, "IMAGE_REPO"),
        None,
        "non-daemon local.env keys are not copied"
    );
    assert!(sources.contains(&("PORT", Source::Process)));
    assert!(sources.contains(&("MAHCODE_DATA_DIR", Source::DaemonEnv)));
    assert!(sources.contains(&("MAHCODE_ALLOWED_ORIGINS", Source::LocalEnv)));
}

#[test]
fn invalid_host_or_port_falls_through_to_next_source() {
    let process = |k: &str| match k {
        "HOST" => Some("my-macbook".to_string()),
        "PORT" => Some("http".to_string()),
        _ => None,
    };
    let local = entries(&[("HOST", "0.0.0.0"), ("PORT", "4041")]);
    let (merged, _) = merge(&process, &[], &local);
    assert_eq!(get(&merged, "HOST"), Some("0.0.0.0"));
    assert_eq!(get(&merged, "PORT"), Some("4041"));
    assert!(acceptable("HOST", "localhost"));
    assert!(acceptable("HOST", "::1"));
    assert!(!acceptable("PORT", "0"));
    assert!(!acceptable("MAHCODE_DATA_DIR", "  "));
}

#[test]
fn secret_like_names_are_flagged() {
    assert!(looks_secret("OPENAI_API_KEY"));
    assert!(looks_secret("MAHCODE_API_TOKEN"));
    assert!(!looks_secret("MAHCODE_API_TOKEN_FILE"));
    assert!(!looks_secret("MAHCODE_ALLOWED_ORIGINS"));
}

#[test]
fn render_round_trips_and_quotes_spaces() {
    let original = entries(&[("A", "plain"), ("B", "with space"), ("C", "x#y")]);
    let text = render(&original);
    assert!(text.starts_with("# mahcode daemon environment"));
    assert!(text.contains("B=\"with space\""));
    assert_eq!(parse(&text), original);
}

#[test]
fn expand_entries_resolves_shell_style_references() {
    let parsed = parse(
        "RELAY_HOST=relay.example.com\nRELAY_URL=https://$RELAY_HOST/x\nTOKEN_FILE=${HOME}/.t\nLIT=a$\nMISSING=$NOPE!\n",
    );
    let lookup = |k: &str| (k == "HOME").then(|| "/Users/me".to_string());
    let out = expand_entries(&parsed, &lookup);
    assert_eq!(get(&out, "RELAY_URL"), Some("https://relay.example.com/x"));
    assert_eq!(get(&out, "TOKEN_FILE"), Some("/Users/me/.t"));
    assert_eq!(get(&out, "LIT"), Some("a$"));
    assert_eq!(get(&out, "MISSING"), Some("!"));
}
