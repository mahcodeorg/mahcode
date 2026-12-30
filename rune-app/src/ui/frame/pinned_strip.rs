//! Compact pinned-session chips in the wide header bar.
//! Matches `frontend/src/components/shell/PinnedSessionsStrip.tsx`.

use rune::{Color, El, ScrollSpec, row, text};

use crate::model::overview::types::Session;
use crate::model::sidebar::status::{SessionUiState, session_ui_state};
use crate::model::sidebar::time::parse_timestamp_ms;
use crate::ui::State;
use crate::ui::kit::{self, RingState, Theme, focusable, icons, radius, size, space};

/// Pinned sessions sorted by pin time (oldest first), archived ones excluded.
pub fn pinned_sessions<'a>(sessions: &'a [Session]) -> Vec<&'a Session> {
    let mut pinned: Vec<&'a Session> = sessions
        .iter()
        .filter(|s| s.pinned_at.is_some() && s.archived_at.is_none())
        .collect();
    pinned.sort_by_key(|s| parse_timestamp_ms(s.pinned_at.as_deref()));
    pinned
}

fn ring_state(state: SessionUiState) -> RingState {
    match state {
        SessionUiState::NeedsYou => RingState::NeedsYou,
        SessionUiState::Working => RingState::Working,
        SessionUiState::Failed => RingState::Failed,
        SessionUiState::DoneUnread => RingState::DoneUnread,
        SessionUiState::Done => RingState::Done,
        SessionUiState::Idle => RingState::Idle,
    }
}

/// Renders the pinned-session chip strip for `HeaderBar`, or `None` when nothing is pinned.
pub fn view(s: &State, theme: &Theme, reduced_motion: bool) -> Option<El> {
    let sessions = s.overview.store.sessions().data?;
    let pinned = pinned_sessions(sessions);
    if pinned.is_empty() {
        return None;
    }

    let active_id = s.chat_id();
    let mut strip = row()
        .key("pinned-strip")
        .h(28.0)
        .max_w(480.0)
        .shrink_by(1.0)
        .px(space::XS)
        .gap(space::XS)
        .center_y()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .no_window_drag();

    for session in pinned {
        let title = session.label();
        let active = active_id.as_deref() == Some(session.id.as_str());
        let hovered = s.sidebar.hovered_pinned.as_deref() == Some(session.id.as_str());
        let state = if session.compacting || session.summarizing {
            SessionUiState::Working
        } else {
            session_ui_state(session, false)
        };
        let mark = if state == SessionUiState::Working {
            kit::spinner_ring(theme, 12.0, theme.accent, reduced_motion)
        } else {
            kit::state_ring(theme, ring_state(state))
        };

        let open_id = session.id.clone();
        let hover_id = session.id.clone();
        let unpin_id = session.id.clone();
        let show_x = hovered || active;

        let mut chip = focusable(row(), theme)
            .key(format!("pinned-chip-{}", session.id))
            .h(24.0)
            .shrink_by(0.0)
            .px(6.0)
            .gap(6.0)
            .center_y()
            .radius(radius::S)
            .border(
                1.0,
                if active {
                    theme.border
                } else {
                    Color::TRANSPARENT
                },
            )
            .fill(if active {
                theme.canvas
            } else {
                Color::TRANSPARENT
            })
            .hover_fill(if active { theme.canvas } else { theme.hover })
            .role("button")
            .label(title.clone())
            .help(title.clone())
            .on_hover_change(move |st: &mut State, is_hovered, _| {
                if is_hovered {
                    st.sidebar.hovered_pinned = Some(hover_id.clone());
                } else if st.sidebar.hovered_pinned.as_deref() == Some(hover_id.as_str()) {
                    st.sidebar.hovered_pinned = None;
                }
            })
            .on_press(move |st: &mut State| st.open_listed(&open_id))
            .child(mark)
            .child(
                text(title.clone())
                    .font(theme.text(size::SMALL, 400.0))
                    .color(if active { theme.fg } else { theme.muted })
                    .max_w(160.0)
                    .truncate(),
            );

        if show_x {
            chip = chip.child(
                focusable(row(), theme)
                    .key(format!("pinned-unpin-{}", session.id))
                    .size(16.0, 16.0)
                    .shrink_by(0.0)
                    .center()
                    .radius(4.0)
                    .hover_fill(theme.raised)
                    .role("button")
                    .label(format!("Unpin {title}"))
                    .on_press(move |st: &mut State| st.toggle_pin_session(&unpin_id))
                    .child(icons::view(&icons::CLOSE, 11.0, theme.faint)),
            );
        }

        strip = strip.child(chip);
    }

    Some(strip)
}
