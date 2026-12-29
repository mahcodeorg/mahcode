//! Mapping sidebar model types onto `ui::kit` rows, following `BotRow.tsx`, `SessionMiniRow.tsx`
//! and `ChildWorkspaceCard`.

use chrono::{DateTime, Local};
use rune::{Color, Cursor, Drag, El, Phase, PointerKind, Shadow, Spring, Tx, el, row};
use serde_json::Value;

use super::super::State;
use super::super::kit::{
    self, BotNotice, BotRowData, GaugeTone, MenuAnchor, RingState, SessionRowData, Theme, icons,
    radius,
};
use super::drag::{DRAG_THRESHOLD, drop_place_for, row_shift_y};
use super::face;
use super::projects::SidebarMaps;
use crate::model::model_label::split_effort;
use crate::model::overview::types::Session;
use crate::model::sidebar::model_info::{
    ContextGauge, GaugeLevel, ModelFamily, context_gauge, model_family, short_model_name,
};
use crate::model::sidebar::order::DropPlace;
use crate::model::sidebar::status::{
    BotStatusTone, SessionUiState, bot_counts_text, bot_role, bot_row_status, session_ui_state,
};
use crate::model::sidebar::time::{format_ago, short_ago};
use crate::model::sidebar::tree::WorkspaceNode;
use crate::model::types::{Bot, Model};

/// What every row of one build shares.
pub struct Ctx<'a> {
    pub maps: &'a SidebarMaps<'a>,
    pub now_ms: i64,
    pub theme: &'a Theme,
    pub window_height: f32,
    pub reduced_motion: bool,
}

pub fn ring_state(state: SessionUiState) -> RingState {
    match state {
        SessionUiState::NeedsYou => RingState::NeedsYou,
        SessionUiState::Working => RingState::Working,
        SessionUiState::Failed => RingState::Failed,
        SessionUiState::DoneUnread => RingState::DoneUnread,
        SessionUiState::Done => RingState::Done,
        SessionUiState::Idle => RingState::Idle,
    }
}

fn gauge_tone(level: GaugeLevel) -> GaugeTone {
    match level {
        GaugeLevel::Ok => GaugeTone::Ok,
        GaugeLevel::Warn => GaugeTone::Warn,
        GaugeLevel::Danger => GaugeTone::Danger,
    }
}

fn family_slug(family: ModelFamily) -> &'static str {
    match family {
        ModelFamily::Claude => "claude",
        ModelFamily::Gemini => "gemini",
        ModelFamily::OpenAi => "openai",
        ModelFamily::DeepSeek => "deepseek",
        ModelFamily::Other => "other",
        ModelFamily::Neutral => "neutral",
    }
}

/// The model's short name and family, unless the person hides models.
fn pill(s: &State, model_id: Option<&str>) -> Option<(String, &'static str)> {
    s.sidebar
        .store
        .ui_state
        .prefs
        .sidebar
        .show_models
        .then(|| short_model_name(model_id))
        .flatten()
        .map(|name| (name, family_slug(model_family(model_id))))
}

/// The window the daemon reports, else the model catalog's.
fn gauge(
    models: &[Model],
    tokens: Option<u64>,
    reported: Option<u64>,
    model: Option<&str>,
) -> ContextGauge {
    let catalog = || {
        let base = split_effort(model?).0;
        models
            .iter()
            .find(|m| Some(m.id.as_str()) == model || split_effort(&m.id).0 == base)?
            .context_window
    };
    context_gauge(tokens, reported.filter(|w| *w > 0).or_else(catalog))
}

/// `Quota · 14:30` with the reset time, as on the web.
fn quota_label(blocked: &Value) -> Option<String> {
    let stamp = blocked
        .get("resets_at")
        .and_then(Value::as_str)
        .or_else(|| blocked.get("resume_at").and_then(Value::as_str))?;
    let at = DateTime::parse_from_rfc3339(stamp)
        .ok()?
        .with_timezone(&Local);
    let today = Local::now().date_naive();
    let clock = at.format("%H:%M");
    Some(if at.date_naive() == today {
        format!("Quota · {clock}")
    } else if today.succ_opt() == Some(at.date_naive()) {
        format!("Quota · Tomorrow, {clock}")
    } else {
        format!("Quota · {}, {clock}", at.format("%-d %b"))
    })
}

fn status_color(theme: &Theme, tone: BotStatusTone) -> Color {
    match tone {
        BotStatusTone::Accent | BotStatusTone::Compacted => theme.accent,
        BotStatusTone::Working => theme.working,
        BotStatusTone::Warn => theme.warn,
        BotStatusTone::Danger => theme.danger,
        BotStatusTone::Success => theme.success,
    }
}

/// The ring and badge of a bot, in the web's order (`botAvatarNotice`, then the activity).
pub fn bot_notice(bot: &Bot, running_managed: usize) -> BotNotice {
    if bot.compacting || bot.summarizing {
        BotNotice::None
    } else if bot.running() {
        BotNotice::Working
    } else if bot.attention.is_some() || bot.details.access_waiting > 0 {
        BotNotice::Attention
    } else if bot.unread {
        BotNotice::Unread
    } else if running_managed > 0 {
        BotNotice::Waiting
    } else if bot.details.compacted_since_read
        && bot.details.quota_blocked.is_none()
        && bot.status != "faulted"
    {
        BotNotice::Compacted
    } else {
        BotNotice::None
    }
}

fn running_managed(cx: &Ctx<'_>, bot: &Bot) -> usize {
    cx.maps
        .running_by_owner
        .get(bot.session_id.as_str())
        .copied()
        .unwrap_or(0)
}

fn selected(s: &State, bot: &Bot) -> bool {
    s.selected.as_deref() == Some(bot.id.as_str()) && s.managed.is_none()
}

/// A bot in the folded strip.
pub fn bot_face_el(s: &State, bot: &Bot, cx: &Ctx<'_>) -> El {
    let bot_id = bot.id.clone();
    kit::face_button(
        cx.theme,
        &format!("bot-{}", bot.id),
        face(bot),
        bot_notice(bot, running_managed(cx, bot)),
        selected(s, bot),
        move |state: &mut State| state.select(&bot_id),
    )
}

pub fn bot_row_el(s: &State, bot: &Bot, cx: &Ctx<'_>, drag_spec: Option<(&str, &[String])>) -> El {
    let theme = cx.theme;
    let session = cx.maps.sessions_by_id.get(bot.session_id.as_str()).copied();
    let running = running_managed(cx, bot);
    let mut status = bot_row_status(bot, running, bot.compacting || bot.summarizing);
    if let Some(status) = &mut status
        && status.tone == BotStatusTone::Warn
        && let Some(label) = bot.details.quota_blocked.as_ref().and_then(quota_label)
    {
        status.label = label;
    }
    let status_ref = status
        .as_ref()
        .map(|st| (st.label.as_str(), status_color(theme, st.tone)));

    let role = bot_role(bot);
    let model_id = bot
        .selected_model
        .as_deref()
        .or_else(|| session.and_then(|x| x.selected_model.as_deref()));
    let model = pill(s, model_id);
    let gauge = gauge(
        &s.models,
        bot.details.context_tokens,
        session.and_then(|x| x.context_window),
        model_id,
    );
    let counts = bot_counts_text(
        bot.details.managed_session_count,
        bot.details.schedule_count,
    );
    let last_at = session.map(|x| x.last_message_at.as_deref().unwrap_or(&x.updated_at));
    let ago = format_ago(last_at, cx.now_ms);

    let bot_id = bot.id.clone();
    let bot_name = bot.name.clone();
    let has_role = role.as_deref().is_some_and(|r| !r.is_empty());
    let menu_btn_key = format!("bot-menu-{}", bot.id);
    let show_menu_btn = s.sidebar.hovered_bot.as_deref() == Some(bot.id.as_str())
        || s.sidebar.focused_bot.as_deref() == Some(bot.id.as_str())
        || s.sidebar.menu.as_ref().is_some_and(|m| m.bot_id == bot.id);

    let mut inner = kit::bot_row(
        theme,
        &format!("bot-{}", bot.id),
        BotRowData {
            face: face(bot),
            name: &bot.name,
            status: status_ref,
            role: role.as_deref(),
            gauge_ratio: gauge.ratio,
            gauge_label: &gauge.percent_label,
            gauge_tone: gauge_tone(gauge.level),
            model: model.as_ref().map(|(n, f)| (n.as_str(), *f)),
            counts: &counts,
            ago: &ago,
            notice: bot_notice(bot, running),
            selected: selected(s, bot),
        },
        move |state: &mut State| state.select(&bot_id),
    );

    if let Some((section_key, section_ids)) = drag_spec {
        let reduced = cx.reduced_motion;
        let win_h = cx.window_height;
        let d_sec = section_key.to_owned();
        let d_id = bot.id.clone();
        let d_ids = section_ids.to_vec();
        let handle_drag = move |st: &mut State, drag: &mut Drag, tx: &mut Tx| match drag.phase {
            Phase::Down => {
                st.begin_bot_drag(d_sec.clone(), d_id.clone(), d_ids.clone(), drag.h);
            }
            Phase::Move => {
                let wy = drag.start_y + drag.dy;
                st.update_bot_drag(drag.dy, wy, win_h, tx);
            }
            Phase::Up => {
                st.finish_bot_drag(drag.cancelled || drag.escaped, reduced, tx);
            }
        };
        let handle_lp_drag = handle_drag.clone();
        inner = inner
            .drag_threshold(DRAG_THRESHOLD)
            .on_drag(handle_drag)
            .on_long_press_drag(handle_lp_drag);
    }

    let hover_id = bot.id.clone();
    let focus_id = bot.id.clone();
    let sec_id = bot.id.clone();
    let lp_id = bot.id.clone();
    let btn_id = bot.id.clone();
    let btn_anchor_key = menu_btn_key.clone();
    let btn_return_key = menu_btn_key.clone();

    let menu_btn = kit::focusable(row(), theme)
        .key(menu_btn_key)
        .pin(
            None,
            Some(if has_role { 6.0 } else { 14.0 }),
            Some(6.0),
            None,
        )
        .size(20.0, 20.0)
        .center()
        .radius(radius::S)
        .role("button")
        .label(format!("{bot_name} actions"))
        .cursor(Cursor::Pointer)
        .hover_fill(theme.raised)
        .opacity(if show_menu_btn { 1.0 } else { 0.0 })
        .on_press(move |st: &mut State, _tx: &mut Tx| {
            st.open_bot_menu(
                btn_id.clone(),
                MenuAnchor::Key(btn_anchor_key.clone()),
                Some(btn_return_key.clone()),
            );
        })
        .child(icons::view(&icons::MORE_HORIZONTAL, 13.0, theme.muted));

    let sec_focus_key = format!("bot-{}", bot.id);
    let lp_focus_key = sec_focus_key.clone();

    let mut wrap = el()
        .key(format!("bot-wrap-{}", bot.id))
        .w_full()
        .min_w(0.0)
        .on_hover_change(move |st: &mut State, hovered, _tx| {
            if hovered {
                st.sidebar.hovered_bot = Some(hover_id.clone());
            } else if st.sidebar.hovered_bot.as_deref() == Some(hover_id.as_str()) {
                st.sidebar.hovered_bot = None;
            }
        })
        .on_focus_within_change(move |st: &mut State, focused, _tx| {
            if focused {
                st.sidebar.focused_bot = Some(focus_id.clone());
            } else if st.sidebar.focused_bot.as_deref() == Some(focus_id.as_str()) {
                st.sidebar.focused_bot = None;
            }
        })
        .on_secondary_press(move |st: &mut State, p, tx| {
            let ret = tx
                .focused()
                .map(str::to_owned)
                .or_else(|| Some(sec_focus_key.clone()));
            st.open_bot_menu(sec_id.clone(), MenuAnchor::Point([p.x, p.y]), ret);
        })
        .long_press_pointer_kinds([PointerKind::Touch])
        .on_long_press(move |st: &mut State, p, tx| {
            let ret = tx
                .focused()
                .map(str::to_owned)
                .or_else(|| Some(lp_focus_key.clone()));
            st.open_bot_menu(lp_id.clone(), MenuAnchor::Point([p.x, p.y]), ret);
        })
        .child(inner)
        .child(menu_btn);

    if let Some((section_key, _section_ids)) = drag_spec {
        let is_dragged = s
            .sidebar
            .drag
            .as_ref()
            .is_some_and(|d| d.section_key == section_key && d.bot_id == bot.id);
        let shift_y = s
            .sidebar
            .drag
            .as_ref()
            .map_or(0.0, |d| row_shift_y(d, section_key, &bot.id));
        let drop_place = s
            .sidebar
            .drag
            .as_ref()
            .and_then(|d| drop_place_for(d, section_key, &bot.id));

        if let Some(place) = drop_place {
            let pin_top = (place == DropPlace::Before).then_some(-1.0);
            let pin_bottom = (place == DropPlace::After).then_some(-1.0);
            wrap = wrap.child(
                el().key(format!("drop-line-{}", bot.id))
                    .pin(Some(4.0), pin_top, Some(4.0), pin_bottom)
                    .h(2.0)
                    .radius(radius::PILL)
                    .fill(theme.accent),
            );
        }

        if is_dragged {
            wrap = wrap
                .radius(radius::M)
                .fill(theme.panel.alpha(0.96))
                .border(1.0, theme.accent.alpha(0.45))
                .box_shadow(Shadow {
                    x: 0.0,
                    y: 8.0,
                    blur: 20.0,
                    spread: 0.0,
                    color: Color::srgb(0x000000).alpha(if theme.dark { 0.45 } else { 0.16 }),
                    inset: false,
                })
                .transform_matrix([1.015, 0.0, 0.0, 1.015, 0.0, shift_y]);
        } else {
            if shift_y.abs() > 0.1 {
                wrap = wrap.transform_matrix([1.0, 0.0, 0.0, 1.0, 0.0, shift_y]);
            }
            if !cx.reduced_motion {
                wrap = wrap.reflow_motion(Spring::SMOOTH);
            }
        }
    }

    wrap
}

fn last_at(session: &Session) -> &str {
    session
        .last_message_at
        .as_deref()
        .unwrap_or(&session.updated_at)
}

pub fn session_row_el(s: &State, session: &Session, cx: &Ctx<'_>) -> El {
    let title = session.label();
    let model_id = session.selected_model.as_deref();
    let model = pill(s, model_id);
    let gauge = gauge(
        &s.models,
        session.context_tokens,
        session.context_window,
        model_id,
    );
    let ago = short_ago(&format_ago(Some(last_at(session)), cx.now_ms));
    let activity = if session.summarizing {
        Some("Summarizing")
    } else if session.compacting {
        Some("Compacting")
    } else {
        None
    };
    let state = if activity.is_some() {
        RingState::Working
    } else {
        ring_state(session_ui_state(session, false))
    };
    let session_id = session.id.clone();
    kit::session_row(
        cx.theme,
        &format!("sess-{}", session.id),
        SessionRowData {
            title: &title,
            state,
            note: activity,
            gauge: &gauge.percent_label,
            model: model.as_ref().map(|(n, f)| (n.as_str(), *f)),
            ago: &ago,
            pinned: session.pinned_at.is_some(),
            selected: s.managed.as_deref() == Some(session.id.as_str()),
        },
        move |st: &mut State| st.open_listed(&session_id),
    )
}

pub fn worktree_row_el(s: &State, node: &WorkspaceNode, cx: &Ctx<'_>) -> El {
    let branch = node
        .workspace
        .git
        .as_ref()
        .map(|g| g.branch.as_deref().unwrap_or("detached"));
    // Pressing opens the session last spoken in; the web opens the workspace's tabs.
    let latest = node
        .sessions
        .iter()
        .max_by(|a, b| last_at(a).cmp(last_at(b)))
        .map(|x| x.id.clone());
    let selected = s
        .managed
        .as_deref()
        .is_some_and(|open| latest.as_deref() == Some(open))
        && node.workspace.kind != crate::model::sidebar::types::WorkspaceKind::Primary;
    let on_press = latest.map(|id| move |st: &mut State| st.open_listed(&id));

    kit::worktree_row(
        cx.theme,
        &format!("wt-{}", node.workspace.id),
        &node.label,
        branch,
        ring_state(node.state),
        selected,
        on_press,
    )
}
