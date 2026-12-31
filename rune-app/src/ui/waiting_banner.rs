//! The slim banner above the message box listing running managed sessions.
//! Stays mounted while managed sessions run, even when the parent bot is active,
//! so the status line appears above it without shifting the layout.

use rune::{Easing, El, LoopSpec, el, row, text};

use super::kit::{self, Shimmer, space};
use super::{State, Theme, chat};
use crate::model::overview::types::Session;

/// How many sessions the banner shows as buttons before folding them behind Show.
const INLINE_LIMIT: usize = 2;

/// The banner's words for `count` running managed sessions while the parent is idle.
pub fn label(count: usize) -> String {
    if count == 1 {
        "Waiting on 1 managed session…".to_owned()
    } else {
        format!("Waiting on {count} managed sessions…")
    }
}

/// The banner's words for `count` running managed sessions while the parent is active.
pub fn running_label(count: usize) -> String {
    if count == 1 {
        "1 managed session running…".to_owned()
    } else {
        format!("{count} managed sessions running…")
    }
}

/// A session's name on its button: trimmed title, else the agent, else "Untitled session".
pub fn title(session: &Session) -> String {
    let title = session.title.as_deref().unwrap_or("").trim();
    if !title.is_empty() {
        title.to_owned()
    } else if !session.agent.is_empty() {
        session.agent.clone()
    } else {
        "Untitled session".to_owned()
    }
}

/// One small button that opens `session`.
fn session_button(session: &Session, theme: &Theme) -> El {
    let name = title(session);
    let open_id = session.id.clone();
    kit::focusable(row(), theme)
        .key(format!("waiting-session-{}", session.id))
        .max_w(180.0)
        .radius(6.0)
        .border(1.0, theme.border)
        .fill(theme.panel)
        .px(8.0)
        .py(2.0)
        .role("button")
        .label(format!("Open {name}"))
        .help(name.clone())
        .on_press(move |s: &mut State| s.open_managed(&open_id))
        .child(
            text(name)
                .font(theme.text(11.0, 500.0))
                .color(theme.muted)
                .truncate()
                .min_w(0.0),
        )
}

/// The Show / Hide text button for a banner with more sessions than [`INLINE_LIMIT`].
fn toggle_button(theme: &Theme, key: &str, open: bool) -> El {
    let words = if open { "Hide" } else { "Show" };
    let toggle_key = key.to_owned();
    kit::focusable(row(), theme)
        .key(format!("{key}-toggle"))
        .px(6.0)
        .py(2.0)
        .radius(6.0)
        .role("button")
        .label(words)
        .help(if open {
            "Hide the waiting sessions"
        } else {
            "Show the waiting sessions"
        })
        .on_press(move |s: &mut State| s.toggle(&toggle_key))
        .child(text(words).font(theme.text(11.0, 500.0)).color(theme.muted))
}

pub fn view(
    s: &State,
    session_id: &str,
    theme: &Theme,
    narrow: bool,
    reduced_motion: bool,
) -> Option<El> {
    let running: Vec<&Session> = s
        .overview
        .store
        .managed(session_id)
        .into_iter()
        .filter(|session| session.running())
        .collect();
    if running.is_empty() {
        return None;
    }
    let active = s.running(session_id)
        || s.chats
            .get(session_id)
            .is_some_and(|c| c.awaiting_status.is_some());
    let count = running.len();
    let words = if active {
        running_label(count)
    } else {
        label(count)
    };
    let key = format!("waiting-{}", session_id);
    let open = s.expanded.contains(&key);
    let fold = count > INLINE_LIMIT;
    let shown: &[&Session] = if fold && !open { &[] } else { &running };

    let mut box_row = row()
        .w_full()
        .radius(8.0)
        .border(1.0, theme.accent.alpha(0.25))
        .fill(theme.accent.alpha(0.06))
        .px(10.0)
        .py(6.0)
        .gap(8.0)
        .center_y()
        .flex_wrap()
        .child(kit::pulse_dot(
            format!("waiting-dot-{}", session_id),
            6.0,
            theme.accent,
            true,
            reduced_motion,
        ))
        .child(kit::shimmer(
            theme,
            Shimmer {
                key: format!("waiting-label-{}", session_id),
                font: theme.text(12.0, 500.0),
                color: Some(theme.muted),
                highlight: Some(theme.accent),
                active: true,
                reduced_motion,
            },
            &words,
        ));
    for session in shown {
        box_row = box_row.child(session_button(session, theme));
    }
    if fold {
        box_row = box_row
            .child(el().grow(1.0).min_w(0.0))
            .child(toggle_button(theme, &key, open));
    }
    if !reduced_motion {
        let light = el()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .inert()
            .clip_fade_x(0.0)
            .child(
                el().absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .linear_gradient(
                        90.0_f32.to_radians(),
                        [
                            (0.0, theme.accent.alpha(0.0)),
                            (0.5, theme.accent.alpha(0.08)),
                            (1.0, theme.accent.alpha(0.0)),
                        ],
                    )
                    .looping(
                        LoopSpec::slide(3.6, [-1.0, 0.0], [1.0, 0.0]).easing(Easing::EASE_IN_OUT),
                    ),
            );
        box_row = box_row.child(light);
    }
    Some(
        row()
            .key("waiting-banner")
            .w_full()
            .justify_center()
            .pb(space::S)
            .child(
                chat::column(narrow)
                    .key("waiting-col")
                    .child(box_row.key("waiting-box")),
            ),
    )
}
