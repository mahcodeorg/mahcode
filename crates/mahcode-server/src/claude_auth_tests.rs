use super::*;

#[test]
fn clean_token_trims_and_rejects_blank_or_spaced() {
    assert_eq!(clean_token("  sk-ant-oat01-abc\n").as_deref(), Some("sk-ant-oat01-abc"));
    assert_eq!(clean_token("   "), None);
    assert_eq!(clean_token("two words"), None);
}

#[test]
fn pick_token_prefers_cli_variable_then_alias() {
    assert_eq!(pick_token(Some("a"), Some("b")).as_deref(), Some("a"));
    assert_eq!(pick_token(Some(""), Some("b")).as_deref(), Some("b"));
    assert_eq!(pick_token(None, None), None);
}

#[test]
fn parse_shell_output_ignores_profile_noise() {
    let out = format!("welcome banner\n{BEGIN}\n\nsk-alias\n{END}trailing");
    assert_eq!(parse_shell_output(&out).as_deref(), Some("sk-alias"));
    let out = format!("{BEGIN}\nsk-cli\nsk-alias\n{END}");
    assert_eq!(parse_shell_output(&out).as_deref(), Some("sk-cli"));
    let out = format!("{BEGIN}\n\n\n{END}");
    assert_eq!(parse_shell_output(&out), None);
    assert_eq!(parse_shell_output("no markers"), None);
}

#[test]
fn extract_setup_token_strips_ansi_and_finds_token() {
    let raw = "Opening browser...\n\x1b[32msk-ant-oat01-AbCdEf1234567890_xyz-9876543210\x1b[0m\r\nDone!\n";
    assert_eq!(
        extract_setup_token(raw).as_deref(),
        Some("sk-ant-oat01-AbCdEf1234567890_xyz-9876543210")
    );
    assert_eq!(extract_setup_token("no token here"), None);
    assert_eq!(extract_setup_token("sk-ant-oat01-short"), None);
    // Streaming waits for a delimiter when eof=false so partial chunks aren't truncated.
    assert_eq!(
        extract_setup_token_streaming("sk-ant-oat01-AbCdEf1234567890_xyz-9876543210", false),
        None
    );
    assert_eq!(
        extract_setup_token_streaming("sk-ant-oat01-AbCdEf1234567890_xyz-9876543210\n", false).as_deref(),
        Some("sk-ant-oat01-AbCdEf1234567890_xyz-9876543210")
    );
}

mod store {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use super::*;

    struct Fake {
        store: TokenStore,
        file: PathBuf,
        env: Arc<Mutex<HashMap<String, String>>>,
        shell: Arc<Mutex<ShellProbe>>,
        shells: Arc<AtomicUsize>,
        _dir: tempfile::TempDir,
    }

    fn fake(shell: ShellProbe) -> Fake {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("secrets/claude-oauth-token");
        let env: Arc<Mutex<HashMap<String, String>>> = Arc::default();
        let shell = Arc::new(Mutex::new(shell));
        let shells = Arc::new(AtomicUsize::new(0));
        let (e, s, n) = (env.clone(), shell.clone(), shells.clone());
        let store = TokenStore::new(
            Box::new(move |key| e.lock().unwrap().get(key).cloned()),
            Some((file.clone(), true)),
            Box::new(move || {
                n.fetch_add(1, Ordering::SeqCst);
                let answer = s.lock().unwrap().clone();
                Box::pin(async move { answer })
            }),
        );
        Fake { store, file, env, shell, shells, _dir: dir }
    }

    fn write(fake: &Fake, token: &str) {
        std::fs::create_dir_all(fake.file.parent().unwrap()).unwrap();
        std::fs::write(&fake.file, format!("{token}\n")).unwrap();
    }

    #[tokio::test]
    async fn repeated_checks_start_the_login_shell_once() {
        for answer in [ShellProbe::Answered(None), ShellProbe::Failed] {
            let fake = fake(answer);
            for _ in 0..5 {
                assert_eq!(fake.store.token().await, None);
            }
            assert_eq!(fake.shells.load(Ordering::SeqCst), 1);
        }
    }

    #[tokio::test]
    async fn a_later_shell_timeout_keeps_the_known_token() {
        let fake = fake(ShellProbe::Answered(Some("from-shell".into())));
        assert_eq!(fake.store.token().await.as_deref(), Some("from-shell"));
        *fake.shell.lock().unwrap() = ShellProbe::Failed;
        assert_eq!(fake.store.token().await.as_deref(), Some("from-shell"));
        assert_eq!(fake.shells.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_token_file_added_or_changed_is_noticed() {
        let fake = fake(ShellProbe::Answered(None));
        assert_eq!(fake.store.token().await, None);
        write(&fake, "first");
        assert_eq!(fake.store.token().await.as_deref(), Some("first"));
        write(&fake, "second");
        assert_eq!(fake.store.token().await.as_deref(), Some("second"));
        std::fs::remove_file(&fake.file).unwrap();
        assert_eq!(fake.store.token().await, None);
    }

    #[tokio::test]
    async fn a_saved_token_wins_over_an_old_env_or_shell_one() {
        let env = fake(ShellProbe::Answered(None));
        env.env.lock().unwrap().insert(CLI_VAR.into(), "old".into());
        let saved = env.store.save("new").await.unwrap();
        assert_eq!(saved.shadowed_by, Some(TokenSource::Env));
        assert_eq!(env.store.token().await.as_deref(), Some("new"));
        // Editing the file by hand returns to the documented order.
        write(&env, "edited");
        assert_eq!(env.store.token().await.as_deref(), Some("old"));

        let shell = fake(ShellProbe::Answered(Some("old".into())));
        assert_eq!(shell.store.token().await.as_deref(), Some("old"));
        let saved = shell.store.save("new").await.unwrap();
        assert_eq!(saved.shadowed_by, Some(TokenSource::LoginShell));
        assert_eq!(shell.store.token().await.as_deref(), Some("new"));
    }

    #[tokio::test]
    async fn a_slow_lookup_does_not_overwrite_a_token_saved_meanwhile() {
        let dir = tempfile::tempdir().unwrap();
        let release = Arc::new(tokio::sync::Notify::new());
        let gate = release.clone();
        let store = Arc::new(TokenStore::new(
            Box::new(|_| None),
            Some((dir.path().join("token"), true)),
            Box::new(move || {
                let gate = gate.clone();
                Box::pin(async move {
                    gate.notified().await;
                    ShellProbe::Answered(Some("stale".into()))
                })
            }),
        ));
        let lookup = tokio::spawn({
            let store = store.clone();
            async move { store.token().await }
        });
        tokio::task::yield_now().await;
        let save = tokio::spawn({
            let store = store.clone();
            async move { store.save("fresh").await.map(|_| ()) }
        });
        release.notify_one();
        assert_eq!(lookup.await.unwrap().as_deref(), Some("stale"));
        save.await.unwrap().unwrap();
        assert_eq!(store.token().await.as_deref(), Some("fresh"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_token_file_is_private_and_an_open_one_is_tightened() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let fake = fake(ShellProbe::Answered(None));
        fake.store.save("one").await.unwrap();
        assert_eq!(mode(&fake.file), 0o600);
        assert_eq!(mode(fake.file.parent().unwrap()), 0o700);

        std::fs::set_permissions(&fake.file, std::fs::Permissions::from_mode(0o644)).unwrap();
        fake.store.token().await;
        assert_eq!(mode(&fake.file), 0o600);

        std::fs::set_permissions(&fake.file, std::fs::Permissions::from_mode(0o644)).unwrap();
        fake.store.save("two").await.unwrap();
        assert_eq!(mode(&fake.file), 0o600);
        assert_eq!(std::fs::read_dir(fake.file.parent().unwrap()).unwrap().count(), 1);
    }
}
