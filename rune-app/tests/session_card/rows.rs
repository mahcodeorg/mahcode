use super::*;

#[test]
fn session_card_mcp_row_matches_other_rows_in_normal_case() {
    let mut h = Harness::new("card-mcp-row", WIDE);
    h.open("plain");

    assert!(
        h.shows("session-card-mcp"),
        "session card should render session-card-mcp row"
    );
    let label = h.text("session-card-mcp");
    assert!(
        label.contains("MCP servers"),
        "MCP row should use normal-case 'MCP servers', got: {label:?}"
    );

    // Same horizontal columns as the other rows (e.g. session-card-changes).
    let changes = h.rect("session-card-changes").expect("changes row");
    let mcp = h.rect("session-card-mcp").expect("mcp row");
    assert!(
        (changes[0] - mcp[0]).abs() < 1.0 && (changes[2] - mcp[2]).abs() < 1.0,
        "MCP row should align with other rows: changes={changes:?} mcp={mcp:?}"
    );
}

#[test]
fn phone_sheet_rows_are_40px_while_floating_card_stays_32px() {
    let mut phone = Harness::new("card-phone-row-h", PHONE);
    phone.open("plain");
    phone.click("overview-toggle");
    for key in [
        "session-card-changes",
        "session-card-subagents",
        "session-card-mcp",
    ] {
        let r = phone.rect(key).unwrap_or_else(|| panic!("missing {key}"));
        assert!(
            r[3] >= 40.0,
            "phone sheet row {key} should be at least 40 px tall, got {}",
            r[3]
        );
    }

    let mut wide = Harness::new("card-wide-row-h", WIDE);
    wide.open("plain");
    let r = wide.rect("session-card-changes").expect("wide changes row");
    assert!(
        r[3] < 36.0,
        "floating card row should stay 32 px tall, got {}",
        r[3]
    );
}

#[test]
fn long_paths_in_changes_stay_inside_phone_sheet_with_large_text() {
    let source = fixtures("card-long-path");
    let long_path = "very/deeply/nested/directory/structure/with/a/really_long_filename_that_must_truncate_cleanly.rs";
    if let Source::Fixtures(dir) = &source {
        let msgs = json!([
            {"id": "u1", "role": "user", "content": "Edit.", "created_at": "2026-03-01T10:00:00Z"},
            reply("a1", json!([
                call("c1", "write", json!({"path": long_path, "content": "one\ntwo\n"}), "ok", None),
            ])),
        ]);
        std::fs::write(dir.join("m_plain.json"), msgs.to_string()).unwrap();
    }
    let (send, requests) = mpsc::channel();
    let (command, commands) = mpsc::channel();
    let mut state = State::new(source.name(), send);
    state.overview.connect(command);
    state
        .overview
        .store
        .apply(&Want::Sessions, api::fetch(&source, &Want::Sessions));
    state.retry();
    loader::serve_pending(&mut state, &requests, &source);
    let mut spec = AppSpec::without_init("test", PHONE, ui::view);
    spec.poll = Some(ui::poll);
    let rt = App::new(spec)
        .init(move || state)
        .headless_runtime(PHONE, Env::new(true, 1.4));
    let mut h = Harness {
        rt,
        requests,
        commands,
        source,
    };
    h.serve();
    h.open("plain");
    h.click("overview-toggle");
    h.click("session-card-changes");

    let sheet = h.rect("overview-sheet").expect("phone sheet");
    let file_key = format!("session-card-file-{long_path}");
    let jump_key = format!("session-card-jump-{long_path}");
    let file_r = h.rect(&file_key).expect("file row");
    let jump_r = h.rect(&jump_key).expect("jump button");
    assert!(
        file_r[0] >= sheet[0] && file_r[0] + file_r[2] <= sheet[0] + sheet[2] + 1.0,
        "file row must stay inside sheet: sheet={sheet:?} file={file_r:?}"
    );
    assert!(
        jump_r[0] + jump_r[2] <= sheet[0] + sheet[2] + 1.0,
        "jump button must stay inside sheet: sheet={sheet:?} jump={jump_r:?}"
    );
}

#[test]
fn compacting_in_phone_bar_opens_live_compaction() {
    use mahcode_app::model::overview::api::Data;

    let mut h = Harness::new("card-phone-compacting", PHONE);
    h.rt.update(|s, _| {
        let mut sessions = s
            .overview
            .store
            .sessions()
            .data
            .unwrap_or_default()
            .to_vec();
        if let Some(p) = sessions.iter_mut().find(|x| x.id == "plain") {
            p.compacting = true;
        }
        s.overview
            .store
            .apply(&Want::Sessions, Ok(Data::Sessions(sessions)));
    });
    h.open("plain");
    assert!(h.shows("phone-compaction"));
    h.click("phone-compaction");
    assert!(
        h.rt.state.overview.compaction_live.is_some(),
        "clicking Compacting in phone bar should open live compaction view"
    );
}
