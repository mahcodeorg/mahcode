//! Gallery showcase for the projects sidebar kit components and every state.

use rune::{El, col, row};

use super::{Gallery, section, toggle};
use crate::ui::kit::{
    self, BotNotice, BotRowData, GaugeTone, RingState, SessionRowData, Theme, avatar, space,
};

fn face(name: &'static str, icon: &'static str, mood: avatar::Mood) -> avatar::Face<'static> {
    avatar::Face {
        name,
        icon,
        color: "purple",
        mood,
    }
}

pub fn view(g: &Gallery, theme: &Theme) -> El {
    let pills = row()
        .w_full()
        .flex_wrap()
        .gap(space::S)
        .center_y()
        .child(kit::model_pill(theme, "opus 4.5", "claude"))
        .child(kit::model_pill(theme, "gemini 4 neon", "gemini"))
        .child(kit::model_pill(theme, "gpt 5", "openai"))
        .child(kit::model_pill(theme, "deepseek r1", "deepseek"))
        .child(kit::model_pill(theme, "qwen 3", "other"))
        .child(kit::model_pill(theme, "custom", "neutral"));

    let gauges = row()
        .w_full()
        .flex_wrap()
        .gap(space::L)
        .center_y()
        .child(kit::context_gauge(theme, Some(0.18), "18%", GaugeTone::Ok))
        .child(kit::context_gauge(
            theme,
            Some(0.75),
            "75%",
            GaugeTone::Warn,
        ))
        .child(kit::context_gauge(
            theme,
            Some(0.95),
            "95%",
            GaugeTone::Danger,
        ))
        .child(kit::context_gauge(theme, None, "—", GaugeTone::Ok));

    let rings = row()
        .w_full()
        .flex_wrap()
        .gap(space::M)
        .center_y()
        .child(kit::state_ring(theme, RingState::Idle))
        .child(kit::state_ring(theme, RingState::Done))
        .child(kit::state_ring(theme, RingState::DoneUnread))
        .child(kit::state_ring(theme, RingState::Working))
        .child(kit::state_ring(theme, RingState::Failed))
        .child(kit::state_ring(theme, RingState::NeedsYou));

    let bot_rows = col()
        .w_full()
        .max_w(336.0)
        .gap(space::HAIR)
        .child(kit::bot_row(
            theme,
            "g-bot-idle",
            BotRowData {
                face: face("Atlas", "avatar:200", avatar::Mood::Idle),
                name: "Atlas Planner",
                status: None,
                role: Some("Coordinates roadmap work and reviews diffs"),
                gauge_ratio: Some(0.33),
                gauge_label: "33%",
                gauge_tone: GaugeTone::Ok,
                model: Some(("opus", "claude")),
                counts: "",
                ago: "7m ago",
                notice: BotNotice::None,
                selected: false,
            },
            |_: &mut Gallery| {},
        ))
        .child(kit::bot_row(
            theme,
            "g-bot-selected",
            BotRowData {
                face: face("Harbor", "avatar:216", avatar::Mood::Thinking),
                name: "Harbor Runner",
                status: Some(("Waiting", theme.accent)),
                role: Some("Builds an experimental native workspace app"),
                gauge_ratio: Some(0.32),
                gauge_label: "32%",
                gauge_tone: GaugeTone::Ok,
                model: Some(("opus", "claude")),
                counts: "2 sessions",
                ago: "1m ago",
                notice: BotNotice::Waiting,
                selected: true,
            },
            |_: &mut Gallery| {},
        ))
        .child(kit::bot_row(
            theme,
            "g-bot-working",
            BotRowData {
                face: face("Cobalt", "avatar:202", avatar::Mood::Thinking),
                name: "Cobalt Builder",
                status: Some(("Working", theme.accent)),
                role: Some("Refactoring layout primitives"),
                gauge_ratio: Some(0.74),
                gauge_label: "74%",
                gauge_tone: GaugeTone::Warn,
                model: Some(("gemini 4 neon", "gemini")),
                counts: "1 session",
                ago: "now",
                notice: BotNotice::Working,
                selected: false,
            },
            |_: &mut Gallery| {},
        ))
        .child(kit::bot_row(
            theme,
            "g-bot-compacted",
            BotRowData {
                face: face("Quarry", "avatar:214", avatar::Mood::Sleepy),
                name: "Quarry Artist",
                status: Some(("Compacted", theme.accent)),
                role: Some("Generates icon sets and themes"),
                gauge_ratio: Some(0.02),
                gauge_label: "2%",
                gauge_tone: GaugeTone::Ok,
                model: Some(("gemini 4 neon", "gemini")),
                counts: "1 schedule",
                ago: "22h ago",
                notice: BotNotice::Compacted,
                selected: false,
            },
            |_: &mut Gallery| {},
        ))
        .child(kit::bot_row(
            theme,
            "g-bot-unread",
            BotRowData {
                face: face("Signal", "avatar:236", avatar::Mood::Happy),
                name: "Signal Relay",
                status: Some(("New reply", theme.success)),
                role: Some("Cross-team status updates"),
                gauge_ratio: Some(0.07),
                gauge_label: "7%",
                gauge_tone: GaugeTone::Ok,
                model: Some(("opus", "claude")),
                counts: "",
                ago: "3m ago",
                notice: BotNotice::Unread,
                selected: false,
            },
            |_: &mut Gallery| {},
        ))
        .child(kit::bot_row(
            theme,
            "g-bot-attention",
            BotRowData {
                face: face("Beacon", "avatar:207", avatar::Mood::Asking),
                name: "Beacon Guard",
                status: Some(("Needs permission", theme.working)),
                role: Some("Awaiting folder access approval"),
                gauge_ratio: Some(0.41),
                gauge_label: "41%",
                gauge_tone: GaugeTone::Ok,
                model: Some(("gpt 5", "openai")),
                counts: "",
                ago: "12m ago",
                notice: BotNotice::Attention,
                selected: false,
            },
            |_: &mut Gallery| {},
        ))
        .child(kit::bot_row(
            theme,
            "g-bot-failed",
            BotRowData {
                face: face("Slate", "avatar:209", avatar::Mood::Idle),
                name: "Slate Indexer",
                status: Some(("Failed", theme.danger)),
                role: Some("Last indexing pass exited with an error"),
                gauge_ratio: Some(0.92),
                gauge_label: "92%",
                gauge_tone: GaugeTone::Danger,
                model: Some(("deepseek r1", "deepseek")),
                counts: "",
                ago: "4h ago",
                notice: BotNotice::None,
                selected: false,
            },
            |_: &mut Gallery| {},
        ));

    let open = !g.open.contains("g-proj-open");
    let folded = g.open.contains("g-proj-folded");
    let project_body = col()
        .w_full()
        .gap(space::HAIR)
        .child(kit::section_heading(theme, "Bots"))
        .child(bot_rows)
        .child(kit::section_heading(theme, "Sessions"))
        .child(kit::session_row(
            theme,
            "g-sess-1",
            SessionRowData {
                title: "Combined summary (3 sessions)",
                state: RingState::Idle,
                subtitle: Some("—"),
                ago: "5 days ago",
                selected: false,
            },
            |_: &mut Gallery| {},
        ))
        .child(kit::session_row(
            theme,
            "g-sess-2",
            SessionRowData {
                title: "Active refactor thread",
                state: RingState::Working,
                subtitle: Some("38%"),
                ago: "2m ago",
                selected: true,
            },
            |_: &mut Gallery| {},
        ))
        .child(kit::section_heading(theme, "Worktrees"))
        .child(kit::worktree_row(
            theme,
            "g-wt-1",
            "feat-sidebar-cards",
            None,
            RingState::Done,
            false,
            Some(|_: &mut Gallery| {}),
        ))
        .child(kit::worktree_row(
            theme,
            "g-wt-2",
            "feat-theme-tokens",
            Some("demo/feat-theme-tokens"),
            RingState::Working,
            false,
            Some(|_: &mut Gallery| {}),
        ));

    let cards = col()
        .w_full()
        .max_w(336.0)
        .gap(space::S)
        .child(kit::project_card(
            theme,
            "g-proj-open",
            "example-app",
            1,
            Some("main"),
            false,
            open,
            toggle("g-proj-open"),
            project_body,
        ))
        .child(kit::project_card(
            theme,
            "g-proj-folded",
            "folded-archive",
            0,
            Some("release"),
            true,
            folded,
            toggle("g-proj-folded"),
            kit::section_heading(theme, "Sessions"),
        ));

    section(
        theme,
        "Sidebar kit (pills, gauges, rings, cards)",
        vec![pills, gauges, rings, cards],
    )
}
