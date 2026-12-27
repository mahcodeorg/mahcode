use chrono::Utc;
use tempfile::TempDir;

use super::*;
use crate::ProjectRecord;

fn db() -> Database {
    Database::open_in_memory().unwrap()
}

fn add_project(db: &Database) {
    db.insert_project(&ProjectRecord {
        id: "p1".into(),
        path: "/tmp/p1".into(),
        name: "p1".into(),
        created_at: Utc::now(),
    })
    .unwrap();
}

#[test]
fn an_empty_daemon_shows_the_flow_until_it_is_finished() {
    let db = db();
    let first = progress(&db).unwrap();
    assert!(first.show && first.state.is_none() && !first.has_bots);
    save(&db, STARTED).unwrap();
    // A project without a bot is half way through.
    add_project(&db);
    assert!(progress(&db).unwrap().show);
    save(&db, "skipped").unwrap();
    assert!(!progress(&db).unwrap().show);
    // Opening it again from Settings does not bring it back for other devices.
    save(&db, STARTED).unwrap();
    assert_eq!(progress(&db).unwrap().state.as_deref(), Some("skipped"));
}

#[test]
fn a_daemon_in_use_never_shows_the_flow_even_once_emptied() {
    let db = db();
    add_project(&db);
    assert!(!progress(&db).unwrap().show);
    db.delete_project("p1").unwrap();
    assert!(!progress(&db).unwrap().show);
    save(&db, STARTED).unwrap();
    assert!(!progress(&db).unwrap().show);
}

#[test]
fn only_known_states_are_saved() {
    assert!(save(&db(), "existing").is_err());
    assert!(save(&db(), "nonsense").is_err());
}

#[test]
fn engine_answers_are_read_and_unknown_ones_are_not_guessed() {
    assert_eq!(claude_status(r#"{"loggedIn":true}"#), EngineStatus::Ready);
    assert_eq!(
        claude_status(r#"{"loggedIn":false}"#),
        EngineStatus::SignedOut
    );
    assert_eq!(
        claude_status("error: unknown command"),
        EngineStatus::Installed
    );
    assert_eq!(codex_status(true, ""), EngineStatus::Ready);
    assert_eq!(
        codex_status(false, "Not logged in\n"),
        EngineStatus::SignedOut
    );
    assert_eq!(
        codex_status(false, "unrecognized subcommand"),
        EngineStatus::Installed
    );
    assert_eq!(
        antigravity_status(crate::antigravity_discovery::AntigravityAuthStatus::SignedIn),
        EngineStatus::Ready
    );
    assert_eq!(
        antigravity_status(crate::antigravity_discovery::AntigravityAuthStatus::SignedOut),
        EngineStatus::SignedOut
    );
    assert_eq!(
        antigravity_status(crate::antigravity_discovery::AntigravityAuthStatus::Unknown),
        EngineStatus::Installed
    );
}

#[test]
fn free_models_keep_their_order_and_need_to_be_listed() {
    let all = free_models(|_| true);
    assert_eq!(all.len(), 3);
    assert_eq!(all[0], "kilo/kilo-auto/free");
    let listed = free_models(|id| id.ends_with("lightning:free"));
    assert_eq!(listed, ["kilo/nvidia/nemotron-3.5-lightning:free"]);
}

#[test]
fn folder_names_come_from_project_names() {
    assert_eq!(slug("  My Web App! "), "my-web-app");
    assert_eq!(slug("../.."), "project");
}

#[test]
fn a_new_folder_never_takes_one_with_content() {
    let root = TempDir::new().unwrap();
    let first = new_folder(root.path(), "App").unwrap();
    // Still empty, as after a failed attempt: used again.
    assert_eq!(new_folder(root.path(), "App").unwrap(), first);
    std::fs::write(first.join("notes"), "mine").unwrap();
    assert_eq!(
        new_folder(root.path(), "App").unwrap(),
        root.path().join("app-2")
    );
}

#[test]
fn typed_folders_must_exist_and_be_absolute() {
    let home = TempDir::new().unwrap();
    std::fs::create_dir(home.path().join("code")).unwrap();
    std::fs::write(home.path().join("file"), "x").unwrap();
    let real = home.path().canonicalize().unwrap();
    let real = mahcode_core::platform::strip_verbatim_prefix(real);
    assert_eq!(
        existing_folder("~/code", home.path()).unwrap(),
        real.join("code")
    );
    // Leading backslashes after `~` must also be stripped (Windows `~\code`).
    assert_eq!(
        existing_folder(r"~\code", home.path()).unwrap(),
        real.join("code")
    );
    // Exact `~` expands to home itself.
    assert_eq!(existing_folder("~", home.path()).unwrap(), real);
    // `~alice` (without separator) must NOT expand to `<home>/alice`.
    std::fs::create_dir(home.path().join("alice")).unwrap();
    for bad in ["code", "~alice", "~/missing", "~/file"] {
        assert!(existing_folder(bad, home.path()).is_err(), "{bad}");
    }
    let err = existing_folder("code", home.path()).unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("drive letter"),
        "expected drive letter hint, got: {msg}"
    );
}

#[test]
fn strip_verbatim_prefix_handles_drive_and_unc_paths() {
    assert_eq!(
        strip_verbatim_str(r"\\?\C:\Users\dev\code"),
        r"C:\Users\dev\code"
    );
    assert_eq!(
        strip_verbatim_str(r"\\?\UNC\server\share\dir"),
        r"\\server\share\dir"
    );
    assert_eq!(
        strip_verbatim_str(r"\\?\unc\server\share"),
        r"\\server\share"
    );
    assert_eq!(strip_verbatim_str(r"\\?\"), r"\\?\");
    assert_eq!(
        strip_verbatim_str(r"\\?\GLOBALROOT\Device\Harddisk0"),
        r"\\?\GLOBALROOT\Device\Harddisk0"
    );
    assert_eq!(
        strip_verbatim_str(r"\\?\Volume{abc-123}\"),
        r"\\?\Volume{abc-123}\"
    );
    assert_eq!(strip_verbatim_str(r"\\?\C:/forward/slash"), r"C:/forward/slash");
    assert_eq!(strip_verbatim_str("/home/dev/code"), "/home/dev/code");
    assert_eq!(strip_verbatim_str(r"C:\plain\path"), r"C:\plain\path");
    #[cfg(windows)]
    assert_eq!(
        strip_verbatim_prefix(PathBuf::from(r"\\?\C:\repo")),
        PathBuf::from(r"C:\repo")
    );
    #[cfg(not(windows))]
    assert_eq!(
        strip_verbatim_prefix(PathBuf::from(r"\\?\C:\repo")),
        PathBuf::from(r"\\?\C:\repo")
    );
    assert_eq!(
        strip_verbatim_prefix(PathBuf::from("/tmp/repo")),
        PathBuf::from("/tmp/repo")
    );
}

#[test]
fn listing_shows_visible_folders_and_marks_git() {
    let root = TempDir::new().unwrap();
    for dir in ["b", "A/.git", ".hidden"] {
        std::fs::create_dir_all(root.path().join(dir)).unwrap();
    }
    std::fs::write(root.path().join("file"), "x").unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.path().join("b"), root.path().join("link-to-dir")).unwrap();
        std::os::unix::fs::symlink(root.path().join("file"), root.path().join("link-to-file"))
            .unwrap();
        std::os::unix::fs::symlink(root.path().join("nope"), root.path().join("broken-link"))
            .unwrap();
    }
    let listing = list_folders(root.path()).unwrap();
    let names: Vec<_> = listing
        .folders
        .iter()
        .map(|f| (f.name.as_str(), f.git))
        .collect();
    #[cfg(unix)]
    assert_eq!(names, [("A", true), ("b", false), ("link-to-dir", false)]);
    #[cfg(not(unix))]
    assert_eq!(names, [("A", true), ("b", false)]);
    assert!(!listing.truncated);
}

#[test]
fn listing_truncates_after_sorting_and_filtering_dotfiles() {
    let root = TempDir::new().unwrap();
    std::fs::create_dir_all(root.path().join(".hidden-git/.git")).unwrap();
    for i in 0..(MAX_FOLDERS + 5) {
        std::fs::create_dir(root.path().join(format!("dir-{i:04}"))).unwrap();
    }
    let listing = list_folders(root.path()).unwrap();
    assert!(listing.truncated);
    assert_eq!(listing.folders.len(), MAX_FOLDERS);
    assert_eq!(listing.folders[0].name, "dir-0000");
}

fn works(configs: &[&str], key: Option<(&str, &str)>) -> bool {
    let configs: Vec<String> = configs.iter().map(|c| (*c).to_string()).collect();
    codex_works_without_login(&configs, |name| {
        key.filter(|(set, _)| *set == name)
            .map(|(_, value)| value.to_string())
    })
}

#[test]
fn codex_needs_its_sign_in_with_no_config_or_the_openai_provider() {
    assert!(!works(&[], None));
    assert!(!works(&[""], None));
    assert!(!works(&["model = \"gpt-5\"\nmodel_provider = \"openai\""], None));
}

#[test]
fn a_set_key_lets_codex_work_and_an_empty_one_does_not() {
    for name in ["CODEX_API_KEY", "OPENAI_API_KEY", "CODEX_ACCESS_TOKEN"] {
        assert!(works(&[], Some((name, "value"))), "{name}");
        assert!(!works(&[], Some((name, "  "))), "{name}");
    }
    assert!(!works(&[], Some(("OTHER_KEY", "value"))));
}

#[test]
fn another_provider_or_address_lets_codex_work_without_sign_in() {
    let custom = "model_provider = \"proxy\"\n[model_providers.proxy]\nbase_url = \"http://x\"";
    assert!(works(&[custom], None));
    assert!(works(&["model_provider = \"ollama\""], None));
    assert!(works(&["openai_base_url = \"http://x\""], None));
    // The system config counts where the user's is silent, not over it.
    assert!(works(&["model = \"m\"", custom], None));
    assert!(!works(&["model_provider = \"openai\"", custom], None));
}

#[test]
fn a_provider_that_requires_the_openai_sign_in_stays_signed_out() {
    let base = "model_provider = \"p\"\n[model_providers.p]\nrequires_openai_auth = true";
    assert!(!works(&[base], None));
    assert!(works(&[&format!("{base}\nenv_key = \"P_KEY\"")], None));
}

#[test]
fn the_selected_profile_decides_the_provider() {
    let profiles = "[profiles.local]\nmodel_provider = \"ollama\"\n\
                    [profiles.plain]\nmodel_provider = \"openai\"";
    assert!(works(&[&format!("profile = \"local\"\n{profiles}")], None));
    let back = format!("profile = \"plain\"\nmodel_provider = \"ollama\"\n{profiles}");
    assert!(!works(&[&back], None));
    assert!(!works(&[profiles], None), "no profile selected");
}

#[test]
fn a_broken_config_never_calls_codex_signed_out() {
    assert!(works(&["model_provider = "], None));
}
