//! The bot overview in Rune's headless runtime, with made-up bots and sessions. Nothing is sent
//! anywhere: actions are caught on their channel and answered by the test.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::overview::api::{self, Act, Outcome, Refusal, Want};
use mahcode_app::model::overview::worker::{Command, Message};
use mahcode_app::model::source::Source;
use mahcode_app::ui::{self, Request, State, overview};
use rune::{App, AppSpec, Env, Ime, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

const WIDE: (f32, f32) = (1500.0, 900.0);
const MEDIUM: (f32, f32) = (1000.0, 800.0);
const PHONE: (f32, f32) = (390.0, 760.0);

fn messages(prefix: &str) -> Value {
    (0..40)
        .map(|i| {
            json!({
                "id": format!("{prefix}{i:02}"),
                "role": if i % 2 == 0 { "user" } else { "assistant" },
                "content": format!("Message {i}.\n\nA second paragraph, so rows are tall."),
                "created_at": "2026-03-01T10:00:00Z"
            })
        })
        .collect()
}

fn fixtures(name: &str) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let write = |file: &str, body: Value| {
        std::fs::write(dir.join(file), body.to_string()).unwrap();
    };
    write(
        "bots.json",
        json!([{"id": "b1", "session_id": "s1", "name": "Gardener", "icon": "avatar:201",
                "status": "idle", "selected_model": "example/model"}]),
    );
    write("m_s1.json", messages("m"));
    write("m_done.json", messages("d"));
    write(
        "sessions.json",
        json!([
            {"id": "done", "owner_session_id": "s1", "title": "Water the ferns",
             "status": "completed", "updated_at": "2026-03-01T10:00:00Z"},
            {"id": "busy", "owner_session_id": "s1", "title": "Prune the roses",
             "status": "running", "updated_at": "2026-03-01T11:00:00Z"}
        ]),
    );
    write(
        "mcp_s1.json",
        json!([
            {"name": "weather", "source": "project", "status": "connected"},
            {"name": "sensors", "source": "project", "status": "connected"}
        ]),
    );
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    commands: Receiver<Command>,
    source: Source,
    /// Actions asked for, and the last watch list's length.
    acts: Vec<Act>,
    watched: Option<usize>,
}

impl Harness {
    fn new(name: &str, size: (f32, f32)) -> Harness {
        let source = fixtures(name);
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
        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        let mut harness = Harness {
            rt,
            requests,
            commands,
            source,
            acts: Vec::new(),
            watched: None,
        };
        harness.serve();
        if size.0 < 900.0 {
            // On a phone the bots are in the menu drawer.
            harness.click("menu");
        }
        harness.click("bot-b1");
        harness
    }

    fn settle(&mut self) {
        for _ in 0..90 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    /// Answers reads until nothing more is asked; actions are only noted.
    fn serve(&mut self) {
        for _ in 0..5 {
            self.settle();
            for request in self.requests.try_iter().collect::<Vec<_>>() {
                if let Some(reply) = loader::fetch(&self.source, request) {
                    self.rt.update(|state, _| state.apply(reply));
                }
            }
            for command in self.commands.try_iter().collect::<Vec<_>>() {
                match command {
                    Command::Fetch(want) => {
                        let result = api::fetch(&self.source, &want);
                        self.rt.update(|state, _| {
                            state.apply_overview(Message::Fetched(want, result));
                        });
                    }
                    Command::Act(act) => self.acts.push(act),
                    Command::Watch(list) => self.watched = Some(list.len()),
                }
            }
        }
    }

    fn click(&mut self, key: &str) {
        self.rt.click(key);
        self.serve();
    }

    fn answer(&mut self, act: Act, result: Result<Outcome, Refusal>) {
        self.rt
            .update(|state, _| state.apply_overview(Message::Done(act, result)));
        self.serve();
    }

    /// The laid-out left, top, width and height of an element on screen.
    fn rect(&self, key: &str) -> Option<[f32; 4]> {
        // A hidden element is still found, with no size.
        self.rt
            .presented(key)
            .map(|(r, _)| [r[0], r[1], r[2], r[3]])
            .filter(|r| r[2] > 0.0)
    }
}

#[test]
fn a_wide_window_has_the_panel_beside_the_chat_and_can_close_it() {
    let mut h = Harness::new("o-wide", WIDE);
    let panel = h.rect("overview-b1").expect("open from the start");
    let chat = h.rect("chat-s1").unwrap();
    assert!(chat[0] + chat[2] <= panel[0] + 0.5, "{chat:?} {panel:?}");
    assert!(h.watched.is_some_and(|n| n > 0), "kept current while shown");

    h.click("overview-toggle");
    assert!(h.rect("overview-b1").is_none());
    assert_eq!(h.watched, Some(0), "no polling while closed");
    assert!(h.rect("chat-s1").unwrap()[2] > chat[2]);
}

#[test]
fn a_medium_window_lays_the_panel_over_the_chat() {
    let mut h = Harness::new("o-medium", MEDIUM);
    assert!(h.rect("overview-b1").is_none(), "closed from the start");
    let before = h.rect("chat-s1").unwrap();
    h.click("overview-toggle");
    let panel = h.rect("overview-b1").expect("opened");
    assert_eq!(h.rect("chat-s1").unwrap(), before, "the chat stays put");
    assert!(panel[0] < before[0] + before[2]);
    h.click("overview-collapse");
    assert!(h.rect("overview-b1").is_none());
}

#[test]
fn a_phone_shows_the_panel_as_a_bottom_sheet_over_dimmed_chat() {
    let mut h = Harness::new("o-phone", PHONE);
    h.click("overview-toggle");
    let sheet = h.rect("overview-sheet").expect("sheet mounted");
    assert_eq!(sheet[2], PHONE.0);
    assert!(sheet[1] > 0.0, "chat remains visible above sheet");
    assert!(h.rect("overview-sheet-grabber").is_some());
    assert!(h.rect("overview-sheet-backdrop").is_some());
    assert!(h.rect("overview-back").is_none());
    assert!(h.rect("chat-s1").is_some());
    h.click("overview-toggle");
    assert!(h.rect("overview-sheet").is_none());
    assert!(h.rect("chat-s1").is_some());
}

#[test]
fn a_section_folds_and_stays_folded_without_moving_the_chat() {
    let mut h = Harness::new("o-fold", WIDE);
    for id in ["mcp", "sessions", "schedules", "context"] {
        assert!(
            h.rt.state.overview.is_open(id),
            "overview section {id} starts open"
        );
    }
    let chat = h.rect("chat-s1").unwrap();
    let open = h.rect("section-mcp").unwrap()[3];
    h.click("section-mcp-head");
    let folded = h.rect("section-mcp").unwrap()[3];
    assert!(folded < open - 40.0, "{open} {folded}");
    assert_eq!(h.rect("chat-s1").unwrap(), chat);
    h.click("overview-toggle");
    h.click("overview-toggle");
    assert_eq!(h.rect("section-mcp").unwrap()[3], folded, "remembered");
}

#[test]
fn a_session_opens_and_back_returns_to_the_same_place() {
    let mut h = Harness::new("o-open", WIDE);
    let (x, y) = h.rt.find("chat-s1").unwrap();
    h.rt.wheel(x, y, 600.0);
    h.settle();
    let anchor = (0..40)
        .map(|i| format!("m{i:02}"))
        .find(|key| h.rect(key).is_some_and(|r| r[1] > 100.0))
        .expect("a message is visible");
    let before = h.rect(&anchor).unwrap();

    h.click("session-done");
    assert_eq!(h.rt.state.managed_session_id(), Some("done"));
    assert!(h.rect("chat-done").is_some());

    h.click("session-back");
    assert!(h.rt.state.managed_session_id().is_none());
    let after = h.rect(&anchor).expect("still mounted");
    assert!((after[1] - before[1]).abs() < 1.0, "{before:?} {after:?}");
}

#[test]
fn the_composer_of_a_managed_session_sends_to_that_session() {
    let mut h = Harness::new("o-composer", WIDE);
    h.click("session-done");
    assert!(h.rect("draft").is_some());
    h.rt.click("draft");
    h.rt.ime(Ime::Commit("For whom?".into()));
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    h.serve();
    assert_eq!(h.rt.state.outbox.items.len(), 1);
    assert_eq!(h.rt.state.outbox.items[0].session_id, "done");
    assert_eq!(h.rt.state.outbox.items[0].text, "For whom?");
    h.click("session-back");
    assert!(
        h.rt.state.draft.text.is_empty(),
        "bot draft stays untouched"
    );
}

#[test]
fn stop_is_sent_for_the_click_and_a_refusal_is_shown() {
    let mut h = Harness::new("o-stop", WIDE);
    assert!(h.acts.is_empty(), "nothing is done unasked");
    h.click("stop-busy");
    assert_eq!(h.acts, [Act::Stop("busy".into())]);
    assert!(h.rt.state.overview.stopping.contains("busy"));
    h.answer(
        Act::Stop("busy".into()),
        Err(Refusal {
            status: 500,
            message: "no".into(),
        }),
    );
    assert!(h.rt.state.overview.stopping.is_empty());
    let said = h.rt.state.overview.said.as_ref().expect("said");
    assert_eq!(said.1, "Could not stop: no");
}

#[test]
fn delete_asks_first_keeps_a_refusal_and_leaves_on_success() {
    let mut h = Harness::new("o-delete", WIDE);
    h.click("session-done");
    h.click("session-delete");
    h.click("delete-dialog-cancel");
    assert!(h.rt.state.overview.deleting.is_none() && h.acts.is_empty());

    h.click("session-delete");
    assert!(h.acts.is_empty(), "not before the dialog's button");
    h.click("delete-dialog-confirm");
    let act = Act::Delete("done".into());
    assert_eq!(h.acts, std::slice::from_ref(&act));
    h.answer(
        act.clone(),
        Err(Refusal {
            status: 409,
            message: "Still running".into(),
        }),
    );
    let deleting = h.rt.state.overview.deleting.as_ref().expect("still asking");
    assert_eq!(deleting.error.as_deref(), Some("Still running"));
    assert!(!deleting.busy);

    h.click("delete-dialog-confirm");
    h.answer(act, Ok(Outcome::default()));
    assert!(h.rt.state.overview.deleting.is_none());
    assert!(h.rt.state.managed_session_id().is_none(), "back to the bot");
}

#[test]
fn the_floating_card_sits_at_the_top_right() {
    let h = Harness::new("o-float", (1500.0, 900.0));
    let card = h.rect("overview-b1").expect("open from the start");
    assert!((card[2] - 340.0).abs() < 0.5, "{card:?}");
    assert!(
        (card[0] + card[2] - (1500.0 - 16.0)).abs() < 0.5,
        "{card:?}"
    );
    let strip_h = h
        .rect("header-bar")
        .or_else(|| h.rect("tab-strip"))
        .map_or(0.0, |r| r[3]);
    assert!(
        (card[1] - (strip_h + overview::HEADER + overview::MARGIN)).abs() < 0.5,
        "{card:?}"
    );
    // The chat keeps the whole centre underneath; only its content leaves room.
    let chat = h.rect("chat-s1").unwrap();
    assert!(chat[0] + chat[2] <= card[0] + 0.5, "{chat:?} {card:?}");
}

#[test]
fn the_floating_card_is_as_high_as_its_content_on_a_tall_window() {
    let h = Harness::new("o-tall", (1500.0, 2400.0));
    let card = h.rect("overview-b1").expect("open from the start");
    assert!(card[3] < 2400.0 - 88.0, "{card:?}");
}

#[test]
fn the_floating_card_stops_at_the_room_a_low_window_has() {
    let h = Harness::new("o-low", (1500.0, 500.0));
    let card = h.rect("overview-b1").expect("open from the start");
    assert!(card[3] <= 412.0 + 0.5, "{card:?}");
    assert!(card[1] + card[3] <= 500.0 + 0.5, "{card:?}");
}

#[test]
fn the_floating_card_ends_above_the_status_bar() {
    let h = Harness::new("o-bar", (1500.0, 500.0));
    let card = h.rect("overview-b1").expect("open from the start");
    let bar = h
        .rect("status-bar")
        .expect("the bar is shown at this width");
    assert!(
        card[1] + card[3] <= bar[1] + 0.5,
        "the card ends at {} and the bar starts at {}",
        card[1] + card[3],
        bar[1]
    );
}

#[test]
fn the_composer_clears_the_card_and_recentres_when_it_closes() {
    let mut h = Harness::new("o-inset", (1500.0, 900.0));
    let card = h.rect("overview-b1").expect("open from the start");
    let composer = h.rect("composer-box").expect("the message box");
    assert!(
        composer[0] + composer[2] <= card[0] + 0.5,
        "{composer:?} {card:?}"
    );
    h.click("overview-toggle");
    assert!(h.rect("overview-b1").is_none());
    let composer = h.rect("composer-box").expect("the message box");
    let centre = (49.0 + 336.0 + 1500.0) / 2.0;
    let middle = composer[0] + composer[2] / 2.0;
    assert!((middle - centre).abs() < 1.0, "{composer:?}");
}

#[test]
fn a_press_on_the_composer_works_with_the_card_open() {
    let mut h = Harness::new("o-hit", (1500.0, 900.0));
    h.rt.click("draft");
    h.rt.ime(Ime::Commit("Still mine".into()));
    h.settle();
    assert_eq!(h.rt.state.draft.text, "Still mine");
}

#[test]
fn the_context_part_shows_the_compact_button_without_a_fold() {
    let h = Harness::new("o-context", WIDE);
    let context = h.rect("section-context").expect("context part");
    let body = h.rect("section-context-body");
    assert!(body.is_none(), "the context part no longer folds");
    assert!(h.rect("compact-now").is_some(), "the compact button stays");
    let settings = h.rect("context-settings").expect("settings part");
    assert!(
        settings[1] > context[1] + context[3] - 0.5,
        "{settings:?} {context:?}"
    );
    assert!(
        h.rt.find("section-context-head").is_none(),
        "no fold header"
    );
}

#[test]
fn the_settings_button_in_the_context_part_opens_the_preferences() {
    let mut h = Harness::new("o-gear", WIDE);
    assert!(h.rt.state.preferences.session.is_none());
    h.click("overview-settings");
    let ses = h.rt.state.preferences.session.as_ref().expect("opened");
    let bot = h.rt.state.bots.iter().find(|b| b.id == "b1").unwrap();
    assert_eq!(ses.bot_id, bot.id);
}

#[test]
fn the_profile_picture_is_96_square_and_lines_up_with_the_context_part() {
    let h = Harness::new("o-avatar", WIDE);
    let avatar = h.rect("overview-avatar").expect("the avatar tile");
    assert!((avatar[2] - 96.0).abs() < 0.5, "{avatar:?}");
    assert!((avatar[3] - 96.0).abs() < 0.5, "{avatar:?}");
    let profile = h.rect("overview-profile").expect("profile");
    let context = h.rect("section-context").expect("context part");
    assert!(
        (profile[0] - context[0]).abs() < 0.5,
        "profile {profile:?} and context {context:?} share a left edge"
    );
}

#[test]
fn the_floating_header_has_no_settings_gear_and_keeps_refresh_and_collapse() {
    let h = Harness::new("o-header", WIDE);
    let refresh = h.rect("overview-refresh").expect("refresh");
    let collapse = h.rect("overview-collapse").expect("collapse");
    let gear = h
        .rect("overview-settings")
        .expect("gear sits in the content");
    assert!(
        gear[1] > collapse[1] + collapse[3],
        "the gear left the header: {gear:?} {collapse:?}"
    );
    assert!(refresh[1] < gear[1], "refresh stays in the header");
    let card = h.rect("overview-b1").unwrap();
    let header_bottom = collapse[1] + collapse[3];
    assert!(
        header_bottom < card[1] + 36.5,
        "header is 36 high: {collapse:?} {card:?}"
    );
}

fn visible_message_rect(h: &Harness) -> [f32; 4] {
    (0..40)
        .map(|i| format!("m{i:02}"))
        .find_map(|key| h.rect(&key).filter(|r| r[1] > 100.0))
        .expect("a visible transcript message")
}

fn reading_column_left(msg: [f32; 4]) -> f32 {
    use mahcode_app::ui::kit::space;
    const COLUMN: f32 = 780.0;
    msg[0] + (msg[2] - COLUMN).max(0.0) / 2.0 + space::XL
}

#[test]
fn desktop_chat_header_avatar_aligns_with_transcript_column() {
    // 1. Wide window with overview docked open (Place::Beside, inset > 0).
    let mut wide = Harness::new("o-align-wide", WIDE);
    assert!(wide.rect("overview-b1").is_some());
    let av = wide.rect("chat-header-avatar").expect("header avatar");
    let msg = visible_message_rect(&wide);
    let content_left = reading_column_left(msg);
    assert!(
        (av[0] - content_left).abs() < 1.0,
        "docked beside: avatar left {av:?} must match transcript content left {content_left} (row {msg:?})"
    );

    // 2. Wide window with overview closed (inset == 0).
    wide.click("overview-toggle");
    assert!(wide.rect("overview-b1").is_none());
    let av_closed = wide.rect("chat-header-avatar").expect("header avatar");
    let msg_closed = visible_message_rect(&wide);
    let content_left_closed = reading_column_left(msg_closed);
    assert!(
        (av_closed[0] - content_left_closed).abs() < 1.0,
        "beside closed: avatar left {av_closed:?} must match transcript content left {content_left_closed} (row {msg_closed:?})"
    );

    // 3. Medium desktop window (Place::Over, inset == 0).
    let med = Harness::new("o-align-med", MEDIUM);
    assert!(med.rect("overview-b1").is_none());
    let av_med = med.rect("chat-header-avatar").expect("header avatar");
    let msg_med = visible_message_rect(&med);
    let content_left_med = reading_column_left(msg_med);
    assert!(
        (av_med[0] - content_left_med).abs() < 1.0,
        "over mode: avatar left {av_med:?} must match transcript content left {content_left_med} (row {msg_med:?})"
    );
}

fn seed_telemetry_and_quota(h: &mut Harness) {
    use mahcode_app::model::overview::api::Data;
    use mahcode_app::model::overview::quota::Provider;
    use mahcode_app::model::overview::types::{Bucket, Quota, QuotaGroup};
    use mahcode_app::model::socket::Incoming;
    use mahcode_app::model::wire;

    let step_json = r#"{"kind":"event","type":"step_progress","session_id":"s1","step_index":0,
        "duration_ms":10,"token_usage":{"input_tokens":84000,"output_tokens":5,
        "context_window":200000}}"#;
    let msg = wire::parse(step_json).expect("valid step_progress event");
    h.rt.update(|s, _| {
        if let Some(bot) = s.bots.iter_mut().find(|b| b.id == "b1") {
            bot.selected_model = Some("claude-code/claude-sonnet-4".to_owned());
        }
        s.live(Incoming::Messages(vec![msg]));
        let want = Want::Quota {
            provider: Provider::Claude,
            model: String::new(),
            force: false,
        };
        let quota = Quota {
            available: true,
            stale: false,
            fetched_at: None,
            error: None,
            groups: vec![QuotaGroup {
                display_name: "Claude".to_owned(),
                buckets: vec![
                    Bucket {
                        display_name: "5-hour".to_owned(),
                        description: None,
                        window: "5h".to_owned(),
                        remaining_fraction: 0.25,
                        reset_time: None,
                        multiplier: None,
                    },
                    Bucket {
                        display_name: "Weekly".to_owned(),
                        description: None,
                        window: "weekly".to_owned(),
                        remaining_fraction: 0.60,
                        reset_time: None,
                        multiplier: None,
                    },
                ],
            }],
            notes: Vec::new(),
        };
        s.overview.store.apply(&want, Ok(Data::Quota(quota)));
    });
    h.settle();
}

#[test]
fn compact_header_stats_follow_overview_docking_and_fit_header() {
    let mut wide = Harness::new("o-stats-wide", WIDE);
    seed_telemetry_and_quota(&mut wide);

    // Hidden when overview is docked open beside the chat.
    assert!(wide.rect("overview-b1").is_some());
    assert!(wide.rect("chat-header-stats").is_none());

    // Shown when overview is closed on wide window.
    wide.click("overview-toggle");
    let head = wide.rect("chat-head").expect("chat header");
    let stats = wide.rect("chat-header-stats").expect("compact stats shown");
    assert!(wide.rect("header-stat-ctx").is_some());
    assert!(wide.rect("header-stat-quota").is_some());
    let toggle = wide.rect("overview-toggle").expect("toggle button");
    assert!(
        stats[0] >= head[0]
            && stats[0] + stats[2] <= toggle[0] + 0.5
            && stats[1] >= head[1]
            && stats[1] + stats[3] <= head[1] + head[3] + 0.5,
        "stats {stats:?} must fit inside header {head:?} left of toggle {toggle:?}"
    );
    let shown_text: Vec<String> = wide
        .rt
        .elements()
        .into_iter()
        .filter_map(|e| e.text)
        .collect();
    assert!(
        shown_text.iter().any(|t| t == "42%"),
        "expected context 42% in header stats, got {shown_text:?}"
    );
    assert!(
        shown_text.iter().any(|t| t == "75%"),
        "expected constraining quota 75% in header stats, got {shown_text:?}"
    );

    // Clicking compact stats opens telemetry popover.
    assert!(!wide.rt.state.telemetry.is_open());
    wide.click("chat-header-stats");
    assert!(wide.rt.state.telemetry.is_open());

    // Also shown in Place::Over (medium desktop width) without overflowing.
    let mut med = Harness::new("o-stats-med", MEDIUM);
    seed_telemetry_and_quota(&mut med);
    let head_m = med.rect("chat-head").expect("chat header");
    let av_m = med.rect("chat-header-avatar").expect("header avatar");
    let stats_m = med
        .rect("chat-header-stats")
        .expect("compact stats shown in Place::Over");
    let toggle_m = med.rect("overview-toggle").expect("toggle button");
    assert!(stats_m[0] >= av_m[0] + av_m[2]);
    assert!(stats_m[0] + stats_m[2] <= toggle_m[0] + 0.5);
    assert!(stats_m[1] >= head_m[1] && stats_m[1] + stats_m[3] <= head_m[1] + head_m[3] + 0.5);
}
