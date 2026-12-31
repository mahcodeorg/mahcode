//! Subagent (`SubagentRow.tsx`) and `create_session` (`AttachedSessionRow.tsx`) transcript rows,
//! built on `kit::TimelineRow`.

use rune::{El, Tx, text};

use crate::model::attached_session::attached_session_info;
use crate::model::sidebar::model_info::short_model_name;
use crate::model::subagent::{ChildStatus, SubagentCall};
use crate::model::types::ToolCall;
use crate::ui::kit::{self, Theme, TimelineRow, TimelineTone, icons, size};
use crate::ui::state::{ChildKind, ChildRef};
use crate::ui::{State, chat};

pub fn glyph(theme: &Theme, state: ChildStatus, reduced_motion: bool) -> El {
    match state {
        ChildStatus::Running => kit::spinner_ring(theme, 14.0, theme.accent, reduced_motion),
        ChildStatus::Failed => icons::view(&icons::CROSS, 14.0, theme.danger),
        ChildStatus::Unknown => icons::view(&icons::CIRCLE_DASHED, 14.0, theme.faint),
        ChildStatus::Completed => icons::view(&icons::TICK, 14.0, theme.success.alpha(0.8)),
    }
}

fn tone(state: ChildStatus) -> TimelineTone {
    match state {
        ChildStatus::Running => TimelineTone::Running,
        ChildStatus::Failed => TimelineTone::Failed,
        ChildStatus::Completed | ChildStatus::Unknown => TimelineTone::Default,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn view_subagent(
    s: &State,
    overlay_depth: Option<usize>,
    theme: &Theme,
    key: &str,
    call: &ToolCall,
    resolved: Option<&SubagentCall>,
    running: bool,
    open: bool,
    narrow: bool,
    reduced_motion: bool,
) -> El {
    let owned_fallback;
    let sub = match resolved {
        Some(sub) => sub,
        None => {
            owned_fallback = fallback_subagent(call, running);
            &owned_fallback
        }
    };

    let now_ms = chrono::Utc::now().timestamp_millis();
    let elapsed = sub.elapsed_ms(now_ms);
    let meta = match elapsed {
        Some(ms) => format!("{} · {}", sub.status.label(), kit::format_duration(ms)),
        None => sub.status.label().to_owned(),
    };
    let is_running = sub.status == ChildStatus::Running;
    let badge_color = if is_running { theme.accent } else { theme.muted };
    let badge = icons::view(&icons::BOT, 14.0, badge_color);
    let icon = glyph(theme, sub.status, reduced_motion);

    let can_open = sub.session_id.is_some();
    let child_ref = sub.session_id.as_ref().map(|sid| ChildRef {
        session_id: sid.clone(),
        agent: Some(sub.agent.clone()),
        status: Some(sub.status),
        kind: ChildKind::Subagent,
        opener_key: Some(format!("tl-{key}")),
    });

    let details = if can_open {
        sub.summary.as_ref().map(|summary| {
            text(summary.clone())
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.chat_fg)
        })
    } else {
        Some(super::tool::call_details(
            s,
            theme,
            key,
            call,
            None,
            is_running,
            narrow,
        ))
    };

    let row_key = key.to_owned();
    let on_toggle = details.is_some().then(|| {
        move |s: &mut State, tx: &mut Tx| {
            tx.keep_on_screen(format!("tl-{row_key}"));
            s.toggle(&row_key);
        }
    });
    let on_open = child_ref.map(|cref| {
        move |s: &mut State, tx: &mut Tx| match overlay_depth {
            Some(depth) => s.open_child_at(depth, cref.clone(), tx),
            None => s.open_child_from_main(cref.clone(), tx),
        }
    });

    let a11y_label = format!(
        "{} subagent, {}{}",
        sub.agent,
        sub.status.label(),
        if can_open { ", open transcript" } else { "" }
    );
    let open_label = format!("Open {}", sub.agent);
    let tl_key = format!("tl-{key}");

    TimelineRow {
        key: &tl_key,
        icon,
        badge: Some(badge),
        prefix: Some("Started worker"),
        title: &sub.agent,
        subtitle: (!sub.task.is_empty()).then_some(sub.task.as_str()),
        meta: Some(&meta),
        open_label: &open_label,
        open,
        tone: tone(sub.status),
        narrow,
        reduced_motion,
        aria_label: &a11y_label,
    }
    .build(theme, on_open, on_toggle, details)
}

#[allow(clippy::too_many_arguments)]
pub fn view_attached(
    s: &State,
    overlay_depth: Option<usize>,
    theme: &Theme,
    key: &str,
    call: &ToolCall,
    running: bool,
    open: bool,
    narrow: bool,
    reduced_motion: bool,
) -> El {
    let sessions = s.overview.store.sessions().data.unwrap_or(&[]);
    let completed = !(running && call.result.is_none() && !call.is_error);
    let info = attached_session_info(call, !completed, sessions);
    let is_running = info.state == ChildStatus::Running;
    let badge_color = if is_running { theme.accent } else { theme.muted };
    let badge = icons::view(&icons::MESSAGE, 14.0, badge_color);
    let icon = glyph(theme, info.state, reduced_motion);
    let model = short_model_name(info.model.as_deref());

    let can_open = info.id.is_some();
    let child_ref = info.id.as_ref().map(|sid| ChildRef {
        session_id: sid.clone(),
        agent: Some(info.title.clone()),
        status: Some(info.state),
        kind: ChildKind::Attached,
        opener_key: Some(format!("tl-{key}")),
    });

    let details = (!can_open).then(|| {
        if call.result.is_none() && !completed {
            let mut box_col = super::tool::call_details(s, theme, key, call, None, true, narrow);
            box_col = box_col.child(
                text("Creating session…")
                    .font(theme.text(size::TINY, 400.0))
                    .color(theme.faint),
            );
            box_col
        } else {
            super::tool::call_details(s, theme, key, call, None, false, narrow)
        }
    });

    let row_key = key.to_owned();
    let on_toggle = details.is_some().then(|| {
        move |s: &mut State, tx: &mut Tx| {
            tx.keep_on_screen(format!("tl-{row_key}"));
            s.toggle(&row_key);
        }
    });
    let on_open = child_ref.map(|cref| {
        move |s: &mut State, tx: &mut Tx| match overlay_depth {
            Some(depth) => s.open_child_at(depth, cref.clone(), tx),
            None => s.open_child_from_main(cref.clone(), tx),
        }
    });

    let a11y_label = format!(
        "{} session, {}{}",
        info.title,
        info.state.label(),
        if can_open { ", open session" } else { "" }
    );
    let open_label = format!("Open {}", info.title);
    let tl_key = format!("tl-{key}");

    let _ = chat::column(narrow);
    TimelineRow {
        key: &tl_key,
        icon,
        badge: Some(badge),
        prefix: Some("Started worker"),
        title: &info.title,
        subtitle: model.as_deref(),
        meta: Some(info.state.label()),
        open_label: &open_label,
        open,
        tone: tone(info.state),
        narrow,
        reduced_motion,
        aria_label: &a11y_label,
    }
    .build(theme, on_open, on_toggle, details)
}

fn fallback_subagent(call: &ToolCall, running: bool) -> SubagentCall {
    crate::model::subagent::resolve_call(
        call,
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
        &|_| None,
        running,
    )
}
