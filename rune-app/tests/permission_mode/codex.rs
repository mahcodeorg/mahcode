//! Codex draft permission mode filtering tests (mailbox #368-#370).

use super::*;

fn open_draft(srv: &FixtureServer) -> (Harness, Arc<AtomicUsize>) {
    draft_with_message(srv)
}

fn popover_names(h: &mut Harness) -> Vec<String> {
    h.rt.click(PERMISSION_BTN);
    h.rt.frame(1.0 / 60.0);
    let tree = a11y(&h.rt);
    let pop = find_el(&tree, PERMISSION_POPOVER).expect("popover open");
    let mut names = Vec::new();
    collect_names(pop, &mut names);
    names
}

fn close_popover(h: &mut Harness) {
    h.rt.key(key_event(Key::Escape));
    h.rt.frame(1.0 / 60.0);
    assert!(!h.rt.state.permission_picker.open);
}

#[test]
fn codex_model_hides_ask_in_draft_and_non_codex_offers_all_three() {
    let srv = new_session_server();
    let (mut h, _) = open_draft(&srv);

    for codex_id in ["codex/gpt-5.4", "codex-cli/x", "Codex/X", "codex/x#high"] {
        h.rt.update(|s, _| s.new_sessions.picked = Some(codex_id.into()));
        h.rt.frame(1.0 / 60.0);
        let names = popover_names(&mut h);
        assert!(
            names.iter().any(|n| n == "Default (Full access)"),
            "{codex_id}: missing Default"
        );
        assert!(
            names.iter().any(|n| n == "Accept edits"),
            "{codex_id}: missing Accept edits"
        );
        assert!(
            names.iter().any(|n| n == "Full access"),
            "{codex_id}: missing Full access"
        );
        assert!(
            !names.iter().any(|n| n == "Ask for approval"),
            "{codex_id}: Ask should be hidden"
        );
        assert!(find_el(&a11y(&h.rt), "permission-opt-2").is_none());
        close_popover(&mut h);
    }

    for non_codex_id in ["openai/gpt", "anthropic/claude-sonnet-4"] {
        h.rt.update(|s, _| s.new_sessions.picked = Some(non_codex_id.into()));
        h.rt.frame(1.0 / 60.0);
        let names = popover_names(&mut h);
        assert!(
            names.iter().any(|n| n == "Ask for approval"),
            "{non_codex_id}: Ask should be offered"
        );
        assert!(find_el(&a11y(&h.rt), "permission-opt-2").is_some());
        close_popover(&mut h);
    }
}

#[test]
fn default_codex_model_hides_ask_without_explicit_pick() {
    let srv = new_session_server();
    let (mut h, _) = open_draft(&srv);
    h.rt.update(|s, _| {
        s.new_sessions.picked = None;
        s.last_model = None;
        s.models[0].id = "codex/gpt-5.4".into();
        s.models[0].name = "GPT-5.4 Codex".into();
        s.models[0].is_default = true;
    });
    h.rt.frame(1.0 / 60.0);
    assert_eq!(h.rt.state.draft_model().as_deref(), Some("codex/gpt-5.4"));

    let names = popover_names(&mut h);
    assert!(!names.iter().any(|n| n == "Ask for approval"));
    assert!(names.iter().any(|n| n == "Accept edits"));
    assert!(names.iter().any(|n| n == "Full access"));
}

#[test]
fn ask_picked_then_codex_keeps_ask_refuses_send_then_leaves_list_when_changed() {
    let srv = FixtureServer::start(json!({
        "id": "sess-new",
        "selected_model": "codex/gpt-5.4",
        "permission_mode": null,
        "effective_permission_mode": "full-access",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }));
    let (mut h, sent) = open_draft(&srv);
    h.rt.update(|s, _| s.new_sessions.picked = Some("anthropic/claude-sonnet-4".into()));
    h.rt.frame(1.0 / 60.0);

    // Pick "Ask for approval" while on a non-Codex model.
    pick(&mut h, "permission-opt-0");
    assert_eq!(
        h.rt.state.new_sessions.permission_mode,
        Some(PermissionMode::Ask)
    );

    // Switch to a Codex model: Ask stays picked, stays on the button, and stays in the list.
    h.rt.update(|s, _| s.new_sessions.picked = Some("codex/gpt-5.4".into()));
    h.rt.frame(1.0 / 60.0);
    assert_eq!(
        h.rt.state.new_sessions.permission_mode,
        Some(PermissionMode::Ask)
    );
    let tree = a11y(&h.rt);
    let btn = find_el(&tree, PERMISSION_BTN).expect("permission button");
    assert_eq!(
        btn.get("name").and_then(Value::as_str),
        Some("Permission mode: Ask for approval")
    );
    let names = popover_names(&mut h);
    assert!(names.iter().any(|n| n == "Ask for approval"));
    close_popover(&mut h);

    // Sending sends "ask" and is refused with the existing reason.
    refuse_next_patch(&srv);
    send_refused(&mut h);
    assert_eq!(sent.load(Ordering::Relaxed), 0);
    assert_eq!(
        creation_requests(&srv),
        ["create", r#"{"permission_mode":"ask"}"#]
    );
    let why = h.rt.state.new_sessions.failed.values().next().unwrap();
    assert!(why.contains("\"Ask for approval\" was not set"), "{why}");

    // Picking another mode removes Ask from the list.
    pick(&mut h, "permission-opt-1");
    assert_eq!(
        h.rt.state.new_sessions.permission_mode,
        Some(PermissionMode::AcceptEdits)
    );
    let names_after = popover_names(&mut h);
    assert!(!names_after.iter().any(|n| n == "Ask for approval"));
    assert!(find_el(&a11y(&h.rt), "permission-opt-2").is_none());
    close_popover(&mut h);

    // Back on a non-Codex model, Ask is offered again.
    h.rt.update(|s, _| s.new_sessions.picked = Some("anthropic/claude-sonnet-4".into()));
    h.rt.frame(1.0 / 60.0);
    let names_back = popover_names(&mut h);
    assert!(names_back.iter().any(|n| n == "Ask for approval"));
}

#[test]
fn arrow_keys_wrap_shorter_codex_list_and_enter_chooses_highlighted_row() {
    let srv = new_session_server();
    let (mut h, _) = open_draft(&srv);
    h.rt.update(|s, _| s.new_sessions.picked = Some("codex/gpt-5.4".into()));
    h.rt.frame(1.0 / 60.0);

    // Open with Default (active = 0); Up wraps to Full access (2), Up again to Accept edits (1).
    h.rt.click(PERMISSION_BTN);
    h.rt.frame(1.0 / 60.0);
    assert_eq!(h.rt.state.permission_picker.active, 0);

    h.rt.key(key_event(Key::Up));
    h.rt.frame(1.0 / 60.0);
    assert_eq!(h.rt.state.permission_picker.active, 2);

    h.rt.key(key_event(Key::Down));
    h.rt.frame(1.0 / 60.0);
    assert_eq!(h.rt.state.permission_picker.active, 0);

    h.rt.key(key_event(Key::Down));
    h.rt.frame(1.0 / 60.0);
    assert_eq!(h.rt.state.permission_picker.active, 1);

    h.rt.key(key_event(Key::Enter));
    h.rt.frame(1.0 / 60.0);
    assert!(!h.rt.state.permission_picker.open);
    assert_eq!(
        h.rt.state.new_sessions.permission_mode,
        Some(PermissionMode::AcceptEdits)
    );
}

#[test]
fn existing_session_keeps_daemon_list_even_with_codex_model() {
    let srv = FixtureServer::start(json!({
        "id": "sess-1",
        "selected_model": "codex/gpt-5.4",
        "permission_mode": null,
        "effective_permission_mode": "full-access",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }));
    let mut h = Harness::new(&srv, (1200.0, 800.0), true);
    h.rt.update(|s, _| s.bots[0].selected_model = Some("codex/gpt-5.4".into()));
    h.rt.frame(1.0 / 60.0);

    let names = popover_names(&mut h);
    assert!(names.iter().any(|n| n == "Ask for approval"));
    assert!(names.iter().any(|n| n == "Accept edits"));
    assert!(names.iter().any(|n| n == "Full access"));
}

#[test]
fn choose_ignores_ask_if_model_became_codex_before_press() {
    let srv = new_session_server();
    let (mut h, _) = open_draft(&srv);
    h.rt.update(|s, _| s.new_sessions.picked = Some("codex/gpt-5.4".into()));
    h.rt.frame(1.0 / 60.0);

    h.rt.update(|s, tx| s.choose_permission_mode(Some(PermissionMode::Ask), tx));
    assert_eq!(h.rt.state.new_sessions.permission_mode, None);
}

#[test]
fn export_codex_ask_snapshots() {
    if std::env::var_os("SNAP_CODEX_ASK").is_none() {
        return;
    }
    let out_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(".tmp/codex-ask");
    std::fs::create_dir_all(&out_dir).unwrap();

    for (name, size, dark, kept_ask) in [
        ("codex-dark-1200.png", (1200.0, 800.0), true, false),
        ("codex-light-1200.png", (1200.0, 800.0), false, false),
        ("codex-dark-390.png", (390.0, 844.0), true, false),
        ("ask-kept-dark-1200.png", (1200.0, 800.0), true, true),
        ("ask-kept-light-1200.png", (1200.0, 800.0), false, true),
        ("ask-kept-dark-390.png", (390.0, 844.0), true, true),
    ] {
        let (req_tx, _req_rx) = std::sync::mpsc::channel();
        let mut state = State::new("Snapshot".into(), req_tx);
        state.online = true;
        state.bots_loaded = true;
        state.models = vec![mahcode_app::model::types::Model {
            id: "codex/gpt-5.4".into(),
            name: "GPT-5.4 Codex".into(),
            is_default: true,
            ..Default::default()
        }];
        state.choices = state.models.clone();
        state.sidebar.store.projects = vec![mahcode_app::model::sidebar::types::Project {
            id: "p1".into(),
            name: "Demo".into(),
            path: "/fictional/greenhouse".into(),
            ..Default::default()
        }];
        state.sidebar.store.workspaces.insert(
            "p1".into(),
            vec![mahcode_app::model::sidebar::types::Workspace {
                id: "ws-1".into(),
                project_id: "p1".into(),
                name: "main".into(),
                kind: mahcode_app::model::sidebar::types::WorkspaceKind::Primary,
                ..Default::default()
            }],
        );
        state.open_draft_in_project("p1");
        state.new_sessions.picked = Some("codex/gpt-5.4".into());
        if kept_ask {
            state.new_sessions.permission_mode = Some(PermissionMode::Ask);
        }

        let spec = rune::AppSpec::without_init("snap", size, mahcode_app::ui::view);
        let mut stepper = rune::App::new(spec)
            .init(move || state)
            .headless_stepper(
                rune::tooling::HeadlessStepperConfig::default()
                    .size(size.0, size.1)
                    .scale(1.0)
                    .dark(dark),
            )
            .expect("headless stepper");
        let _ = stepper.step_and_read_rgba().unwrap();
        stepper.runtime_mut().click(PERMISSION_BTN);
        for _ in 0..5 {
            let _ = stepper.step_and_read_rgba().unwrap();
        }
        let (frame, _) = stepper.step_and_read_rgba().unwrap();
        let png = rune::encode_png_rgba8(frame.width, frame.height, &frame.bytes).unwrap();
        std::fs::write(out_dir.join(name), png).unwrap();
    }
}
