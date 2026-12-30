//! Headless Runtime tests for Telegram-style message entrance animations.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::app_prefs::{AppPrefs, SettingsSection, UserBubbleStyle};
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::types::{Message, Page, Role};
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::kit::{Theme, Tone};
use mahcode_app::ui::transcript::bubble;
use mahcode_app::ui::transcript::entrance::{self, ENTER_SECS, ENTER_SETTLE_SECS, ENTER_SLIDE_PX};
use mahcode_app::ui::{self, Reply, Request, State};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::json;

const WIDE: (f32, f32) = (1280.0, 820.0);

fn write_fixtures(name: &str) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {
            "id": "b1", "session_id": "s1", "name": "Gardener",
            "description": "Looks after plants", "icon": "avatar:201",
            "status": "idle", "context_enabled": false, "keep_recent_turns": 4,
            "context_tokens": 12000, "auto_compact_tokens": 32000
        },
        {
            "id": "b2", "session_id": "s2", "name": "Cook",
            "description": "Plans meals", "icon": "icon:coffee",
            "status": "idle", "context_enabled": false, "keep_recent_turns": 4,
            "context_tokens": 8000, "auto_compact_tokens": 32000
        }
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(
        dir.join("m_s1.json"),
        json!([
            {
                "id": "m1",
                "role": "user",
                "content": "How are the tomatoes?",
                "created_at": "2026-03-01T10:00:00Z"
            },
            {
                "id": "m2",
                "role": "assistant",
                "content": "They are sprouting well.",
                "created_at": "2026-03-01T10:00:05Z"
            }
        ])
        .to_string(),
    )
    .unwrap();
    std::fs::write(
        dir.join("m_s2.json"),
        json!([
            {
                "id": "m2-1",
                "role": "user",
                "content": "Plan dinner.",
                "created_at": "2026-03-01T10:02:00Z"
            }
        ])
        .to_string(),
    )
    .unwrap();
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    source: Source,
}

impl Harness {
    fn new(name: &str, reduced_motion: bool) -> Self {
        let source = write_fixtures(name);
        let (send, requests) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.link = Some(Box::new(|_| {}));
        state.online = true;
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        let mut app_spec = AppSpec::without_init("msg_entrance", WIDE, ui::view);
        app_spec.poll = Some(ui::poll);
        let mut rt = App::new(app_spec)
            .init(move || state)
            .headless_runtime(WIDE, Env::new(true, 1.0));
        rt.set_system_reduced_motion(reduced_motion);
        rt.frame(0.0);
        Self {
            rt,
            requests,
            source,
        }
    }

    fn tick(&mut self, secs: f64) {
        let dt = 1.0 / 60.0;
        let steps = (secs / dt).round().max(1.0) as usize;
        for _ in 0..steps {
            self.rt.frame(dt);
        }
    }

    fn serve(&mut self) {
        let requests = &self.requests;
        let source = &self.source;
        self.rt
            .update(|s, _| loader::serve_pending(s, requests, source));
    }

    fn select_bot(&mut self, bot_id: &str) {
        let id = bot_id.to_owned();
        self.rt.update(move |s, _| s.select(&id));
        self.serve();
        self.rt.frame(1.0 / 60.0);
    }

    fn live(&mut self, msgs: Vec<ServerMessage>) {
        self.rt.update(move |s, _| s.live(Incoming::Messages(msgs)));
    }
}

#[test]
fn sending_message_animates_in_without_double_anim_on_confirm_and_settles_clean() {
    let mut h = Harness::new("entrance_send", false);
    h.select_bot("b1");

    // Send a new message from the composer.
    h.rt.update(|st, _| {
        st.draft = rune::TextEdit::new("Water the basil please.");
        st.send();
    });
    let sent_id =
        h.rt.state
            .outbox
            .items
            .last()
            .expect("outbox item")
            .id
            .clone();
    assert!(
        h.rt.state.chats["s1"].is_entering(&sent_id),
        "newly sent message should be marked entering"
    );

    h.rt.frame(0.0);
    let wrap_key = entrance::wrapper_key(&sent_id);
    let (r0, o0) =
        h.rt.presented(&wrap_key)
            .expect("entrance wrapper should be mounted on first frame");
    assert!(
        o0 < 0.25,
        "expected initial fade-in opacity < 0.25, got {o0}"
    );

    // Advance partway through the slide-up animation.
    h.tick(ENTER_SECS * 0.45);
    let (r_mid, o_mid) =
        h.rt.presented(&wrap_key)
            .expect("entrance wrapper should stay mounted mid-flight");
    assert!(
        o_mid > o0 && o_mid <= 1.0,
        "opacity should advance monotonically: o0={o0}, o_mid={o_mid}"
    );
    assert!(
        r_mid[1] < r0[1],
        "row should slide upward: y0={}, y_mid={}",
        r0[1],
        r_mid[1]
    );

    // Confirming the optimistic message with the same ID must NOT restart the animation.
    h.live(vec![
        ServerMessage::MessageAccepted {
            message_id: sent_id.clone(),
        },
        ServerMessage::Event(Event::UserMessageAdded {
            session_id: "s1".into(),
            message_id: sent_id.clone(),
            content: "Water the basil please.".into(),
            origin_session_id: None,
            origin_title: None,
            via: None,
        }),
    ]);
    h.rt.frame(1.0 / 60.0);
    let (r_ack, o_ack) =
        h.rt.presented(&wrap_key)
            .expect("wrapper stays mounted until settle");
    assert!(
        o_ack >= o_mid,
        "confirmation must not reset opacity: o_mid={o_mid}, o_ack={o_ack}"
    );
    assert!(
        r_ack[1] <= r_mid[1] + 0.5,
        "confirmation must not jump back down: y_mid={}, y_ack={}",
        r_mid[1],
        r_ack[1]
    );

    // Advance past the settle window: wrapper must be unmounted completely.
    h.tick(ENTER_SETTLE_SECS + 0.05);
    assert!(
        h.rt.state.chats["s1"].entering.is_empty(),
        "entering map must be empty after settling"
    );
    assert!(
        h.rt.presented(&wrap_key).is_none(),
        "settled row must not retain entrance wrapper"
    );
}

#[test]
fn live_message_animates_once_and_streaming_deltas_do_not_retrigger() {
    let mut h = Harness::new("entrance_live_stream", false);
    h.select_bot("b1");

    // First streaming token creates the live assistant message.
    h.live(vec![ServerMessage::Event(Event::TokenDelta {
        session_id: "s1".into(),
        message_id: "a_live".into(),
        delta: "Hello".into(),
    })]);
    assert!(h.rt.state.chats["s1"].is_entering("a_live"));
    h.rt.frame(0.0);

    let wrap_key = entrance::wrapper_key("a_live");
    let (r0, o0) =
        h.rt.presented(&wrap_key)
            .expect("live assistant reply should mount entrance wrapper");
    assert!(o0 < 0.25, "expected initial opacity < 0.25, got {o0}");

    h.tick(ENTER_SECS * 0.4);
    let (r1, o1) =
        h.rt.presented(&wrap_key)
            .expect("wrapper should still be active mid-entrance");
    assert!(o1 > o0, "opacity should increase: o0={o0}, o1={o1}");
    assert!(
        r1[1] < r0[1],
        "y should slide up: y0={}, y1={}",
        r0[1],
        r1[1]
    );

    // Subsequent streaming delta on the same message must NOT restart the animation.
    h.live(vec![ServerMessage::Event(Event::TokenDelta {
        session_id: "s1".into(),
        message_id: "a_live".into(),
        delta: " from the garden!".into(),
    })]);
    h.rt.frame(1.0 / 60.0);
    let (r2, o2) =
        h.rt.presented(&wrap_key)
            .expect("wrapper should remain smooth on delta");
    assert!(o2 >= o1, "delta must not reset opacity: o1={o1}, o2={o2}");
    assert!(
        r2[1] <= r1[1] + 0.5,
        "delta must not jump downward: y1={}, y2={}",
        r1[1],
        r2[1]
    );

    // Wait until fully settled.
    h.tick(ENTER_SETTLE_SECS + 0.05);
    assert!(h.rt.state.chats["s1"].entering.is_empty());
    assert!(h.rt.presented(&wrap_key).is_none());

    // Late streaming delta after settling must NOT re-trigger the animation.
    h.live(vec![ServerMessage::Event(Event::TokenDelta {
        session_id: "s1".into(),
        message_id: "a_live".into(),
        delta: " More text.".into(),
    })]);
    h.rt.frame(1.0 / 60.0);
    assert!(
        h.rt.state.chats["s1"].entering.is_empty(),
        "late streaming delta must not re-enter"
    );
    assert!(
        h.rt.presented(&wrap_key).is_none(),
        "late streaming delta must not remount entrance wrapper"
    );
}

#[test]
fn history_load_chat_switch_and_older_pagination_do_not_animate() {
    let mut h = Harness::new("entrance_history", false);
    h.select_bot("b1");

    // Initial history load must not animate.
    assert!(h.rt.state.chats["s1"].entering.is_empty());
    assert!(h.rt.presented(&entrance::wrapper_key("m1")).is_none());
    assert!(h.rt.presented(&entrance::wrapper_key("m2")).is_none());

    // Older-page pagination must not animate.
    h.rt.update(|s, _| {
        s.apply(Reply::Messages {
            session_id: "s1".into(),
            before: Some("m1".into()),
            page: Ok(Page {
                messages: vec![Message {
                    id: "m0".into(),
                    role: Role::User,
                    content: "Earlier question.".into(),
                    created_at: "2026-03-01T09:50:00Z".into(),
                    ..Message::default()
                }],
                has_more: false,
            }),
        });
    });
    h.rt.frame(0.0);
    assert!(h.rt.state.chats["s1"].entering.is_empty());
    assert!(h.rt.presented(&entrance::wrapper_key("m0")).is_none());

    // Switching chats must not animate existing history in the target chat.
    h.select_bot("b2");
    assert!(h.rt.state.chats["s2"].entering.is_empty());
    assert!(h.rt.presented(&entrance::wrapper_key("m2-1")).is_none());

    // Live message arriving in a background (closed) chat must not queue an entrance.
    h.live(vec![ServerMessage::Event(Event::MessageAdded {
        session_id: "s1".into(),
        message_id: "m_bg".into(),
        role: "assistant".into(),
        content: "Background note.".into(),
    })]);
    assert!(h.rt.state.chats["s1"].entering.is_empty());

    // Switching back to b1 must not animate m_bg either.
    h.select_bot("b1");
    assert!(h.rt.state.chats["s1"].entering.is_empty());
    assert!(h.rt.presented(&entrance::wrapper_key("m_bg")).is_none());
}

#[test]
fn reduced_motion_skips_entrance_animation() {
    let mut h = Harness::new("entrance_reduced_motion", true);
    h.select_bot("b1");

    h.rt.update(|st, _| {
        st.draft = rune::TextEdit::new("Instant message.");
        st.send();
    });
    let sent_id =
        h.rt.state
            .outbox
            .items
            .last()
            .expect("outbox item")
            .id
            .clone();

    h.rt.frame(0.0);
    assert!(
        h.rt.presented(&entrance::wrapper_key(&sent_id)).is_none(),
        "reduced_motion must skip the entrance wrapper completely"
    );

    // Same for an incoming live message.
    h.live(vec![ServerMessage::Event(Event::TokenDelta {
        session_id: "s1".into(),
        message_id: "a_rm".into(),
        delta: "Instant reply.".into(),
    })]);
    h.rt.frame(0.0);
    assert!(
        h.rt.presented(&entrance::wrapper_key("a_rm")).is_none(),
        "reduced_motion must skip entrance wrapper for live replies"
    );

    // Confirm constant is a subtle Telegram-like offset.
    assert!((16.0..=32.0).contains(&ENTER_SLIDE_PX));
}

#[test]
fn app_prefs_serde_defaults_and_round_trip_for_chat_options() {
    // Missing fields from older saved configs fall back cleanly to defaults.
    let loaded: AppPrefs = serde_json::from_str("{}").expect("deserialize empty prefs");
    assert!(loaded.message_animations);
    assert_eq!(loaded.user_bubble_style, UserBubbleStyle::Neutral);

    for style in [
        UserBubbleStyle::Neutral,
        UserBubbleStyle::Tinted,
        UserBubbleStyle::Accent,
        UserBubbleStyle::Outline,
    ] {
        let prefs = AppPrefs {
            message_animations: false,
            user_bubble_style: style,
            ..AppPrefs::default()
        };
        let json = serde_json::to_string(&prefs).expect("serialize prefs");
        let back: AppPrefs = serde_json::from_str(&json).expect("deserialize prefs");
        assert_eq!(back, prefs);
    }
}

#[test]
fn disabling_message_animations_skips_entrance_even_without_reduced_motion() {
    let mut h = Harness::new("entrance_pref_off", false);
    h.select_bot("b1");

    // Disable the user preference while system reduced_motion is false.
    h.rt.update(|st, _| st.set_message_animations(false));
    h.rt.update(|st, _| {
        st.draft = rune::TextEdit::new("No animation please.");
        st.send();
    });
    let sent_id =
        h.rt.state
            .outbox
            .items
            .last()
            .expect("outbox item")
            .id
            .clone();

    h.rt.frame(0.0);
    assert!(
        h.rt.presented(&entrance::wrapper_key(&sent_id)).is_none(),
        "message_animations == false must skip entrance wrapper"
    );

    // Turning it back on re-enables entrance for newly arriving messages.
    h.rt.update(|st, _| st.set_message_animations(true));
    h.live(vec![ServerMessage::Event(Event::TokenDelta {
        session_id: "s1".into(),
        message_id: "a_on".into(),
        delta: "Back on!".into(),
    })]);
    h.rt.frame(0.0);
    assert!(
        h.rt.presented(&entrance::wrapper_key("a_on")).is_some(),
        "re-enabling message_animations should animate new messages again"
    );

    // Toggling off mid-animation clears active entering keys immediately.
    h.rt.update(|st, _| st.set_message_animations(false));
    h.rt.frame(0.0);
    assert!(h.rt.state.chats["s1"].entering.is_empty());
    assert!(h.rt.presented(&entrance::wrapper_key("a_on")).is_none());
}

#[test]
fn user_bubble_style_presets_and_appearance_preview_update() {
    for dark in [true, false] {
        let theme = Theme::new(dark);
        let neutral = bubble::user_colors(&theme, UserBubbleStyle::Neutral);
        let tinted = bubble::user_colors(&theme, UserBubbleStyle::Tinted);
        let accent = bubble::user_colors(&theme, UserBubbleStyle::Accent);
        let outline = bubble::user_colors(&theme, UserBubbleStyle::Outline);

        assert_eq!(neutral.fill, theme.user_surface);
        assert_eq!(neutral.border, theme.user_border);
        assert_eq!(tinted.fill, theme.shades(Tone::Accent).pill);
        assert_eq!(tinted.border, theme.shades(Tone::Accent).pill_border);
        assert_eq!(accent.fill, theme.accent);
        assert_eq!(accent.fg, theme.accent_fg);
        assert_eq!(outline.fill, rune::Color::TRANSPARENT);
        assert_eq!(outline.border, theme.border);
        assert_ne!(neutral.fill, tinted.fill);
        assert_ne!(tinted.fill, accent.fill);
    }

    let mut h = Harness::new("bubble_style_preview", false);
    h.select_bot("b1");
    let rev_before = h.rt.state.chats["s1"].revision;

    h.rt.update(|st, _| {
        st.open_app_settings(Some(SettingsSection::Appearance));
        st.set_user_bubble_style(UserBubbleStyle::Accent);
    });
    h.rt.frame(0.0);

    assert_eq!(
        h.rt.state.app_prefs.user_bubble_style,
        UserBubbleStyle::Accent
    );
    assert!(
        h.rt.state.chats["s1"].revision > rev_before,
        "changing user_bubble_style must bump loaded chat revision to redraw bubbles"
    );
    assert!(
        h.rt.presented("app-settings-appearance-chat").is_some(),
        "Chat group should be visible in Settings -> Appearance"
    );
    assert!(
        h.rt.presented("app-settings-message-animations").is_some(),
        "Message animations switch should be visible"
    );
    assert!(
        h.rt.presented("app-settings-user-bubble-style").is_some(),
        "Your message style selector should be visible"
    );
    assert!(
        h.rt.presented("app-settings-user-bubble-preview").is_some(),
        "Live preview user bubble should be visible"
    );
}
