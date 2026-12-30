//! Gallery showcase for the projects sidebar kit components and every state.

use rune::{Color, El, col, row};

use super::{Gallery, section, toggle};
use crate::ui::kit::{
    self, BotNotice, BotRowData, GaugeTone, GitSummary, ProjectCard, RingState, SessionRowData,
    Theme, avatar, space,
};

fn face(name: &'static str, icon: &'static str, mood: avatar::Mood) -> avatar::Face<'static> {
    avatar::Face {
        name,
        icon,
        color: "purple",
        mood,
        lively: false,
    }
}

/// Key, name, avatar, status word, notice and face of one bot row.
type StateRow = (
    &'static str,
    &'static str,
    &'static str,
    Option<(&'static str, Color)>,
    BotNotice,
    avatar::Mood,
);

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

    // Every state a bot row can be in, one row each.
    use BotNotice as N;
    use GaugeTone as G;
    use avatar::Mood as M;
    let states: [StateRow; 14] = [
        (
            "idle",
            "Atlas Planner",
            "avatar:200",
            None,
            N::None,
            M::Idle,
        ),
        (
            "waiting",
            "Harbor Runner",
            "avatar:216",
            Some(("Waiting", theme.accent)),
            N::Waiting,
            M::Thinking,
        ),
        (
            "working",
            "Cobalt Builder",
            "avatar:202",
            Some(("Working", theme.accent)),
            N::Working,
            M::Thinking,
        ),
        (
            "answer",
            "Beacon Guard",
            "avatar:207",
            Some(("Needs answer", theme.working)),
            N::Attention,
            M::Asking,
        ),
        (
            "permission",
            "Lantern Keeper",
            "avatar:205",
            Some(("Needs permission", theme.working)),
            N::Attention,
            M::Asking,
        ),
        (
            "folder",
            "Pebble Sorter",
            "avatar:203",
            Some(("Wants a folder", theme.working)),
            N::Attention,
            M::Asking,
        ),
        (
            "compacting",
            "Quarry Artist",
            "avatar:214",
            Some(("Compacting…", theme.accent)),
            N::None,
            M::Sleepy,
        ),
        (
            "summarizing",
            "Meadow Scribe",
            "avatar:211",
            Some(("Summarizing", theme.accent)),
            N::None,
            M::Sleepy,
        ),
        (
            "quota",
            "Ember Tester",
            "avatar:208",
            Some(("Quota · 14:30", theme.warn)),
            N::None,
            M::Idle,
        ),
        (
            "failed",
            "Slate Indexer",
            "avatar:209",
            Some(("Failed", theme.danger)),
            N::None,
            M::Idle,
        ),
        (
            "unread",
            "Signal Relay",
            "avatar:236",
            Some(("New reply", theme.success)),
            N::Unread,
            M::Happy,
        ),
        (
            "compacted",
            "Ridge Archivist",
            "avatar:212",
            Some(("Compacted", theme.accent)),
            N::Compacted,
            M::Idle,
        ),
        (
            "long",
            "A bot with a remarkably long name that cannot fit",
            "avatar:215",
            Some(("Needs permission", theme.working)),
            N::Attention,
            M::Asking,
        ),
        (
            "russian",
            "Садовник и хранитель оранжереи",
            "avatar:210",
            Some(("New reply", theme.success)),
            N::Unread,
            M::Happy,
        ),
    ];
    let bot_rows =
        col()
            .w_full()
            .max_w(336.0)
            .gap(space::HAIR)
            .children(states.into_iter().enumerate().map(
                |(i, (id, name, icon, status, notice, mood))| {
                    let (ratio, label, tone) = match i % 4 {
                        0 => (Some(0.33), "33%", G::Ok),
                        1 => (Some(0.74), "74%", G::Warn),
                        2 => (Some(0.02), "2%", G::Ok),
                        _ => (Some(0.93), "93%", G::Danger),
                    };
                    let model = [
                        ("opus", "claude"),
                        ("gemini 4 neon", "gemini"),
                        ("gpt 5", "openai"),
                        ("deepseek r1", "deepseek"),
                    ][i % 4];
                    kit::bot_row(
                        theme,
                        &format!("g-bot-{id}"),
                        BotRowData {
                            menu_room: false,
                            face: face(name, icon, mood),
                            name,
                            project: (id == "waiting").then_some("Garden"),
                            status,
                            role: Some(if id == "russian" {
                                "Поливает папоротники, подрезает розы и ведёт журнал посадок"
                            } else {
                                "Coordinates roadmap work and reviews diffs before they land"
                            }),
                            gauge_ratio: ratio,
                            gauge_label: label,
                            gauge_tone: tone,
                            model: Some(model),
                            counts: if i % 3 == 1 {
                                "2 sessions · 1 schedule"
                            } else {
                                ""
                            },
                            ago: "7m ago",
                            notice,
                            selected: id == "waiting",
                            sessions_room: false,
                        },
                        |_: &mut Gallery| {},
                    )
                },
            ));

    let session = |id: &str, title: &str, state, note, gauge, selected| {
        kit::session_row(
            theme,
            id,
            SessionRowData {
                title,
                state,
                note,
                gauge,
                gauge_tone: GaugeTone::Ok,
                model: Some(("sonnet", "claude")),
                ago: "2m ago",
                pinned: selected,
                selected,
                multi_selected: false,
                menu_room: false,
                reduced_motion: false,
            },
            |_: &mut Gallery| {},
        )
    };

    let open = !g.open.contains("g-proj-open");
    let folded = g.open.contains("g-proj-folded");
    let project_body = col()
        .w_full()
        .gap(space::HAIR)
        .child(kit::fold_heading(
            theme,
            "g-bots-head",
            "Bots",
            true,
            toggle("g-bots"),
        ))
        .child(bot_rows)
        .child(kit::face_strip(
            "g-strip",
            [
                ("Atlas", "avatar:200", N::None),
                ("Signal", "avatar:236", N::Unread),
            ]
            .into_iter()
            .map(|(name, icon, notice)| {
                kit::face_button(
                    theme,
                    &format!("g-face-{name}"),
                    face(name, icon, M::Idle),
                    notice,
                    false,
                    |_: &mut Gallery| {},
                )
            }),
        ))
        .child(kit::section_heading(theme, "Sessions"))
        .child(session(
            "g-sess-1",
            "Combined summary (3 sessions)",
            RingState::Idle,
            None,
            "—",
            false,
        ))
        .child(session(
            "g-sess-2",
            "Active refactor thread",
            RingState::Working,
            None,
            "38%",
            true,
        ))
        .child(session(
            "g-sess-3",
            "Разбор журнала посадок за прошлую весну и осень",
            RingState::NeedsYou,
            Some("Compacting"),
            "91%",
            false,
        ))
        .child(kit::more_row(
            theme,
            "g-more",
            "Show 4 more",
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
        .child(kit::indented([kit::worktree_row(
            theme,
            "g-wt-2",
            "feat-theme-tokens",
            Some("demo/feat-theme-tokens"),
            RingState::Working,
            false,
            Some(|_: &mut Gallery| {}),
        )]));

    let cards = col()
        .w_full()
        .max_w(336.0)
        .gap(space::S)
        .child(kit::project_card(
            theme,
            ProjectCard {
                key: "g-proj-open",
                title: "example-app",
                count: 3,
                git: Some(GitSummary {
                    branch: "main",
                    ..Default::default()
                }),
                mark: None,
                open,
                add: None,
                frame: None,
            },
            toggle("g-proj-open"),
            project_body,
        ))
        .child(kit::project_card(
            theme,
            ProjectCard {
                key: "g-proj-folded",
                title: "folded-project-with-a-very-long-name-indeed",
                count: 0,
                git: Some(GitSummary {
                    branch: "release/2027-spring-cleanup",
                    ..Default::default()
                }),
                mark: Some(RingState::NeedsYou),
                open: folded,
                add: None,
                frame: None,
            },
            toggle("g-proj-folded"),
            kit::section_heading(theme, "Sessions"),
        ));

    section(
        theme,
        "Sidebar kit (pills, gauges, rings, cards)",
        vec![pills, gauges, rings, cards],
    )
}
