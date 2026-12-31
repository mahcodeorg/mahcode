//! A bot's managed sessions listed directly under its row in the Bots/Personal/Projects lists.
//!
//! Matches `frontend/src/components/sidebar/BotSessionList.tsx`.

use rune::{El, col, row, text};

use super::super::State;
use super::super::kit::{self, RingState, Shimmer, Tone, focusable, radius, size};
use super::rows::{Ctx, ring_state};
use crate::model::overview::types::Session;
use crate::model::sidebar::bot_sessions::bot_session_rows;
use crate::model::sidebar::status::{SessionUiState, session_ui_state};
use crate::model::sidebar::time::{format_ago, short_ago};
use crate::model::types::Bot;

fn last_at(session: &Session) -> &str {
    session
        .last_message_at
        .as_deref()
        .unwrap_or(&session.updated_at)
}

fn state_words(state: SessionUiState, quota_amber: bool) -> &'static str {
    if quota_amber {
        "quota limit"
    } else {
        match state {
            SessionUiState::Working => "working",
            SessionUiState::NeedsYou => "needs input",
            SessionUiState::Failed => "failed",
            SessionUiState::DoneUnread => "unread",
            SessionUiState::Done => "done",
            SessionUiState::Idle => "idle",
        }
    }
}

/// Renders the bot's visible managed sessions, or `None` when none should show.
pub fn view(s: &State, bot: &Bot, cx: &Ctx<'_>, sessions: &[&Session]) -> Option<El> {
    if sessions.is_empty() {
        return None;
    }
    let expanded = s.sidebar.bot_sessions_open.contains(&bot.id);
    let show_all = s.sidebar.bot_sessions_all.contains(&bot.id);
    let active_id = s.managed_session_id();
    let res = bot_session_rows(sessions, expanded, show_all, active_id);
    if res.rows.is_empty() {
        return None;
    }

    let theme = cx.theme;
    let row_h = if cx.touch { 40.0 } else { 24.0 };
    let mut list = col()
        .key(format!("bot-sessions-{}", bot.id))
        .w_full()
        .min_w(0.0)
        .pb(4.0);

    for session in res.rows {
        let activity = session.compacting || session.summarizing || session.handing_off;
        let state = if activity {
            SessionUiState::Working
        } else {
            session_ui_state(session, false)
        };
        let working = state == SessionUiState::Working;
        let quota_amber = session.quota_blocked.is_some()
            && state != SessionUiState::Working
            && state != SessionUiState::NeedsYou;
        let selected = active_id == Some(session.id.as_str());
        let title = session.label();
        let ago = short_ago(&format_ago(Some(last_at(session)), cx.now_ms));

        let mark = if working {
            kit::spinner_ring(theme, 10.0, theme.accent, cx.reduced_motion)
        } else if quota_amber {
            kit::dot(theme.warn, 6.0)
        } else {
            let ring = match ring_state(state) {
                RingState::Done => RingState::Idle,
                other => other,
            };
            kit::state_ring(theme, ring)
        };

        let title_el = if working {
            row().grow(1.0).min_w(0.0).center_y().child(kit::shimmer(
                theme,
                Shimmer {
                    key: format!("bot-sess-{}-title", session.id),
                    font: theme.text(12.0, 500.0),
                    color: Some(theme.muted),
                    highlight: Some(theme.fg),
                    active: true,
                    reduced_motion: cx.reduced_motion,
                },
                &title,
            ))
        } else {
            let (weight, color) = if quota_amber {
                (400.0, theme.warn)
            } else if state == SessionUiState::Failed {
                (400.0, theme.danger)
            } else if selected || state == SessionUiState::NeedsYou {
                (500.0, theme.fg)
            } else {
                (400.0, theme.muted)
            };
            text(title.clone())
                .font(theme.text(12.0, weight))
                .color(color)
                .truncate()
                .grow(1.0)
                .min_w(0.0)
        };

        let trailing = if let Some(attn) = session.attention() {
            Some(
                row()
                    .px(4.0)
                    .h(15.0)
                    .shrink_by(0.0)
                    .radius(radius::S)
                    .center_y()
                    .fill(theme.warn.alpha(0.15))
                    .child(
                        text(attn.to_owned())
                            .font(theme.text(10.0, 500.0))
                            .color(theme.shades(Tone::Warn).ink)
                            .shrink_by(0.0),
                    ),
            )
        } else if !ago.is_empty() {
            Some(
                text(ago)
                    .font(theme.text(size::TINY, 400.0))
                    .font_features([(*b"tnum", 1)])
                    .color(theme.faint)
                    .shrink_by(0.0),
            )
        } else {
            None
        };

        let session_id = session.id.clone();
        let drag_sid = session.id.clone();
        let mut item = focusable(row(), theme)
            .key(format!("bot-sess-{}", session.id))
            .w_full()
            .min_w(0.0)
            .h(row_h)
            .pl(54.0)
            .pr(8.0)
            .gap(4.0)
            .center_y()
            .radius(radius::M)
            .role("button")
            .label(format!("{title}, {}", state_words(state, quota_amber)))
            .on_press(move |st: &mut State| st.open_listed(&session_id))
            .drag_payload(crate::ui::tabs::SessionDragPayload {
                session_id: drag_sid,
            })
            .drag_preview_opacity(0.8)
            .child(row().w(12.0).shrink_by(0.0).center().child(mark))
            .child(title_el)
            .children(trailing);
        if selected {
            item = item.fill(theme.selected_wash);
        } else {
            item = item.hover_fill(theme.hover);
        }
        list = list.child(item);
    }

    if expanded && res.over_limit {
        let bot_id = bot.id.clone();
        let label = if show_all {
            "Show less".to_owned()
        } else {
            format!("Show more (+{})", res.hidden_by_limit)
        };
        list = list.child(
            focusable(row(), theme)
                .key(format!("bot-sessions-more-{}", bot.id))
                .w_full()
                .min_w(0.0)
                .h(row_h)
                .pl(70.0)
                .pr(8.0)
                .center_y()
                .radius(radius::M)
                .hover_fill(theme.hover)
                .role("button")
                .label(label.clone())
                .on_press(move |st: &mut State| st.sidebar.toggle_bot_sessions_all(&bot_id))
                .child(
                    text(label)
                        .font(theme.text(size::TINY, 400.0))
                        .color(theme.faint)
                        .truncate(),
                ),
        );
    }

    Some(list)
}
