//! Mapping sidebar model types onto `ui::kit` rows, following `BotRow.tsx`, `SessionMiniRow.tsx`
//! and `ChildWorkspaceCard`.

use std::rc::Rc;

use chrono::{DateTime, Local};
use rune::{Anim, Color, Cursor, Drag, El, PointerKind, Shadow, Spring, Tx, el, row};
use serde_json::Value;

use super::super::State;
use super::super::kit::{
    self, BotNotice, BotRowData, GaugeTone, MenuAnchor, RingState, SessionRowData, Theme, icons,
    radius,
};
use super::drag::{gesture, wrap_key};
use super::face;
use super::projects::SidebarMaps;
use crate::model::model_label::split_effort;
use crate::model::overview::types::Session;
use crate::model::sidebar::model_info::{
    ContextGauge, GaugeLevel, ModelFamily, context_gauge, model_family, short_model_name,
};
use crate::model::sidebar::status::{
    BotStatusTone, SessionUiState, bot_counts_text, bot_role, bot_row_status, session_ui_state,
};
use crate::model::sidebar::time::format_ago;
use crate::model::sidebar::tree::WorkspaceNode;
use crate::model::types::{Bot, Model};

/// What every row of one build shares.
pub struct Ctx<'a> {
    pub maps: &'a SidebarMaps<'a>,
    pub now_ms: i64,
    pub theme: &'a Theme,
    /// No pointer can hover, so what hover would show is always there.
    pub touch: bool,
    /// The menu is the phone's drawer, over the chat.
    pub narrow: bool,
    /// The flat Bots tab: each row names its project in the chip.
    pub flat: bool,
    pub reduced_motion: bool,
    /// Session ids in display order, for Shift+click range selection.
    pub ordered_ids: Rc<[String]>,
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

pub(super) fn family_slug(family: ModelFamily) -> &'static str {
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
pub(super) fn gauge(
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
    if bot.compacting || bot.summarizing || bot.handing_off {
        BotNotice::Compacting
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
    s.selected_bot_id() == Some(bot.id.as_str()) && s.managed_session_id().is_none()
}

/// A bot in the folded strip.
pub fn bot_face_el(s: &State, bot: &Bot, cx: &Ctx<'_>) -> El {
    let bot_id = bot.id.clone();
    let key = format!("bot-{}", bot.id);
    let (menu_id, menu_key) = (bot.id.clone(), key.clone());
    let (held_id, held_key) = (bot.id.clone(), key.clone());
    kit::face_button(
        cx.theme,
        &key,
        face(bot),
        bot_notice(bot, running_managed(cx, bot)),
        selected(s, bot),
        move |state: &mut State| state.select(&bot_id),
    )
    .on_secondary_press(move |st: &mut State, p, tx| {
        let ret = tx
            .focused()
            .map(str::to_owned)
            .unwrap_or_else(|| menu_key.clone());
        st.open_bot_menu(menu_id.clone(), MenuAnchor::Point([p.x, p.y]), Some(ret));
    })
    .long_press_pointer_kinds([PointerKind::Touch])
    .on_long_press(move |st: &mut State, p, tx| {
        let ret = tx
            .focused()
            .map(str::to_owned)
            .unwrap_or_else(|| held_key.clone());
        st.open_bot_menu(held_id.clone(), MenuAnchor::Point([p.x, p.y]), Some(ret));
    })
}

/// `section` names the list the row can be dragged within; `None` for a list of one.
pub fn bot_row_el(s: &State, bot: &Bot, cx: &Ctx<'_>, section: Option<&str>) -> El {
    let theme = cx.theme;
    let session = cx.maps.sessions_by_id.get(bot.session_id.as_str()).copied();
    let running = running_managed(cx, bot);
    let mut status = bot_row_status(
        bot,
        running,
        bot.compacting || bot.summarizing || bot.handing_off,
    );
    // A hand off shows as a summary does, under its own name.
    if let Some(status) = &mut status
        && bot.handing_off
        && !bot.compacting
        && !bot.summarizing
    {
        status.label = "Handing off".to_owned();
    }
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
    let managed: &[&Session] = cx
        .maps
        .managed_by_owner
        .get(bot.session_id.as_str())
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let can_fold =
        crate::model::sidebar::bot_sessions::can_fold_sessions(managed, s.managed_session_id());
    let counts = bot_counts_text(
        if managed.is_empty() {
            bot.details.managed_session_count
        } else {
            0
        },
        bot.details.schedule_count,
    );
    let last_at = session.map(|x| x.last_message_at.as_deref().unwrap_or(&x.updated_at));
    let ago = format_ago(last_at, cx.now_ms);

    let bot_id = bot.id.clone();
    let bot_name = bot.name.clone();
    let has_role = role.as_deref().is_some_and(|r| !r.is_empty());
    let menu_btn_key = format!("bot-menu-{}", bot.id);
    let show_menu_btn = cx.touch
        || s.sidebar.hovered_bot.as_deref() == Some(bot.id.as_str())
        || s.sidebar.focused_bot.as_deref() == Some(bot.id.as_str())
        || s.sidebar.dialog_opener.as_deref() == Some(bot.id.as_str())
        || s.sidebar.menu.as_ref().is_some_and(|m| m.bot_id == bot.id);

    let project_name = cx.flat.then(|| {
        s.sidebar
            .store
            .projects
            .iter()
            .find(|p| p.id == bot.details.project_id)
            .map(|p| p.name.as_str())
    });
    let project_name = project_name.flatten();

    let mut bot_face = face(bot);
    let active_pointer = s.sidebar.hovered_bot.as_deref() == Some(bot.id.as_str())
        || s.sidebar.focused_bot.as_deref() == Some(bot.id.as_str());
    if active_pointer && bot_face.mood == crate::ui::kit::avatar::Mood::Idle {
        bot_face.mood = crate::ui::kit::avatar::Mood::Happy;
        bot_face.lively = true;
    }

    let mut inner = kit::bot_row(
        theme,
        &format!("bot-{}", bot.id),
        BotRowData {
            face: bot_face,
            name: &bot.name,
            project: project_name,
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
            menu_room: show_menu_btn,
            sessions_room: can_fold,
        },
        move |state: &mut State| state.select(&bot_id),
    );

    if let Some(section_key) = section {
        let handler = |held: bool| {
            let (section, id) = (section_key.to_owned(), bot.id.clone());
            move |st: &mut State, drag: &mut Drag, tx: &mut Tx| {
                gesture(st, drag, tx, (&section, &id), held);
            }
        };
        // A finger moving up or down pans the list instead of dragging. In the phone's drawer
        // a row has no drag of its own to hold back the drawer's sideways swipe; a held finger
        // still moves it. A wide window with fingers (a tablet) keeps both.
        if !(cx.narrow && cx.touch) {
            inner = inner.touch_drag_axis(true).on_drag(handler(false));
        }
        inner = inner.on_long_press_drag(handler(true));
    }

    let hover_id = bot.id.clone();
    let focus_id = bot.id.clone();
    let sec_id = bot.id.clone();
    let lp_id = bot.id.clone();
    let btn_id = bot.id.clone();
    let btn_anchor_key = menu_btn_key.clone();
    let btn_return_key = menu_btn_key.clone();

    let mut menu_btn = kit::focusable(row(), theme)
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
    // What cannot be seen takes no press; the row under it does.
    if !show_menu_btn {
        menu_btn = menu_btn.inert();
    }

    let sec_focus_key = format!("bot-{}", bot.id);
    let lp_focus_key = sec_focus_key.clone();

    let mut row_host = el().w_full().min_w(0.0).child(inner).child(menu_btn);
    if can_fold {
        let expanded = s.sidebar.bot_sessions_open.contains(&bot.id);
        let toggle_id = bot.id.clone();
        let chevron = if expanded {
            &icons::CHEVRON_DOWN
        } else {
            &icons::CHEVRON_RIGHT
        };
        let label = if expanded {
            format!("Hide {bot_name}'s sessions")
        } else {
            format!("Show {bot_name}'s sessions")
        };
        let toggle = kit::focusable(row(), theme)
            .key(format!("bot-sessions-toggle-{}", bot.id))
            .pin(
                None,
                None,
                Some(8.0),
                Some(if has_role { 4.0 } else { 12.0 }),
            )
            .h(20.0)
            .px(6.0)
            .gap(1.0)
            .center_y()
            .radius(radius::S)
            .fill(theme.raised.alpha(0.75))
            .hover_fill(theme.raised)
            .cursor(Cursor::Pointer)
            .role("button")
            .label(label)
            .on_press(move |st: &mut State| st.sidebar.toggle_bot_sessions(&toggle_id))
            .child(icons::view(chevron, 12.0, theme.muted))
            .child(
                rune::text(managed.len().to_string())
                    .font(theme.text(11.0, 500.0))
                    .font_features([(*b"tnum", 1)])
                    .color(theme.muted)
                    .shrink_by(0.0),
            );
        row_host = row_host.child(toggle);
    }

    let mut wrap = rune::col()
        .key(wrap_key(&bot.id))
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
                st.sidebar.dialog_opener = None;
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
        .long_press_pointer_kinds([PointerKind::Touch]);
    // A row that can be dragged opens the menu when the held finger lifts without moving.
    if section.is_none() {
        wrap = wrap.on_long_press(move |st: &mut State, p, tx| {
            let ret = tx
                .focused()
                .map(str::to_owned)
                .or_else(|| Some(lp_focus_key.clone()));
            st.open_bot_menu(lp_id.clone(), MenuAnchor::Point([p.x, p.y]), ret);
        });
    }
    wrap = wrap
        .child(row_host)
        .children(super::bot_sessions::view(s, bot, cx, managed));

    match section {
        Some(section_key) => moving(s, bot, cx, section_key, wrap),
        None => wrap,
    }
}

/// Where the row stands while one in its list is dragged or settling, and how the lifted row
/// looks.
fn moving(s: &State, bot: &Bot, cx: &Ctx<'_>, section_key: &str, wrap: El) -> El {
    let theme = cx.theme;
    let drag = s
        .sidebar
        .drag
        .as_ref()
        .filter(|d| d.section_key == section_key);
    let settle = s.sidebar.settle.as_ref();
    let settling = settle.and_then(|x| x.offset(&bot.id));
    let lifted = drag.is_some_and(|d| d.bot_id == bot.id);
    let shift = drag.map_or_else(|| settling.unwrap_or(0.0), |d| d.shift(&bot.id));
    // The lifted row stays with the pointer; after a drop the neighbours are already in place.
    let instant = lifted || settling.is_some() || settle.is_some_and(|x| x.dropped);
    let mut wrap = wrap.offset(0.0, shift).offset_motion(if instant {
        Anim::INSTANT
    } else {
        Spring::SMOOTH.into()
    });
    let gliding = settle.is_some_and(|x| x.lifted.as_deref() == Some(bot.id.as_str()));
    if lifted || gliding {
        let black = Color::srgb(0x000000);
        wrap = wrap
            .raise()
            .radius(radius::L)
            .fill(theme.raised)
            .box_shadow(Shadow {
                x: 0.0,
                y: 10.0,
                blur: 26.0,
                spread: -2.0,
                color: black.alpha(if theme.dark { 0.6 } else { 0.22 }),
                inset: false,
            });
        // Over the row, whose own fills would paint out a border of the wrapper.
        wrap = wrap.child(
            el().key("bot-lift-frame")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(radius::L)
                .border(1.5, theme.accent.alpha(if lifted { 0.8 } else { 0.35 }))
                .inert(),
        );
    }
    wrap
}

/// The session last spoken in; the web opens the workspace's tabs.
fn latest_session(node: &WorkspaceNode) -> Option<String> {
    node.sessions
        .iter()
        .max_by(|a, b| last_at(a).cmp(last_at(b)))
        .map(|x| x.id.clone())
}

/// What pressing a workspace's line does: open the session last spoken in, or, without one
/// yet, start a draft there.
pub(super) fn workspace_opener(node: &WorkspaceNode) -> impl Fn(&mut State) + 'static {
    let latest = latest_session(node);
    let id = node.workspace.id.clone();
    move |st: &mut State| match &latest {
        Some(session) => st.open_listed(session),
        None => st.open_draft_in_workspace(&id, None),
    }
}

fn last_at(session: &Session) -> &str {
    session
        .last_message_at
        .as_deref()
        .unwrap_or(&session.updated_at)
}

pub fn session_row_el(s: &State, session: &Session, cx: &Ctx<'_>) -> El {
    let theme = cx.theme;
    let title = session.label();
    let model_id = session.selected_model.as_deref();
    let model = pill(s, model_id);
    let gauge = gauge(
        &s.models,
        session.context_tokens,
        session.context_window,
        model_id,
    );
    let ago = format_ago(Some(last_at(session)), cx.now_ms);
    let combine = s.combine.job(&session.id);
    let activity = if let Some(job) = combine {
        Some(match job.status.as_str() {
            "failed" => "Failed",
            "paused" => "Paused",
            _ => "Combining…",
        })
    } else if session.handing_off {
        Some("Handing off")
    } else if session.summarizing {
        Some("Summarizing")
    } else if session.compacting {
        Some("Compacting")
    } else {
        None
    };
    let state = if combine.is_some_and(|job| job.needs_attention()) {
        RingState::Failed
    } else if activity.is_some() {
        RingState::Working
    } else {
        ring_state(session_ui_state(session, false))
    };
    let show_menu_btn = cx.touch
        || s.sidebar.hovered_session.as_deref() == Some(session.id.as_str())
        || s.sidebar.focused_session.as_deref() == Some(session.id.as_str())
        || s.sidebar.session_dialog_opener.as_deref() == Some(session.id.as_str())
        || s.sidebar
            .session_menu
            .as_ref()
            .is_some_and(|m| m.session_id == session.id);

    let session_id = session.id.clone();
    let drag_sid = session.id.clone();
    let ordered_ids = Rc::clone(&cx.ordered_ids);
    let row_key = format!("sess-{}", session.id);
    let mut inner = kit::session_row(
        theme,
        &row_key,
        SessionRowData {
            title: &title,
            state,
            note: activity,
            gauge: &gauge.percent_label,
            gauge_tone: gauge_tone(gauge.level),
            model: model.as_ref().map(|(n, f)| (n.as_str(), *f)),
            ago: &ago,
            pinned: session.pinned_at.is_some(),
            selected: s.managed_session_id() == Some(session.id.as_str()),
            multi_selected: s.sidebar.session_selection.selected.contains(&session.id),
            menu_room: show_menu_btn,
            reduced_motion: cx.reduced_motion,
        },
        move |st: &mut State, tx: &mut Tx| {
            super::detail::close(st, tx);
            let mods = tx.mods();
            st.click_session_row(
                &session_id,
                &ordered_ids,
                crate::model::sidebar::selection::ClickModifiers {
                    shift: mods.shift,
                    meta: mods.cmd,
                    ctrl: mods.ctrl,
                },
            );
        },
    );
    inner = inner.on_pressing_change(super::detail::pressing);
    if !(cx.narrow && cx.touch) {
        inner = inner
            .drag_payload(crate::ui::tabs::SessionDragPayload {
                session_id: drag_sid,
            })
            .drag_preview_opacity(0.8);
    }

    let menu_btn = show_menu_btn.then(|| {
        let menu_btn_key = format!("sess-menu-{}", session.id);
        let btn_sid = session.id.clone();
        let btn_anchor_key = menu_btn_key.clone();
        kit::focusable(row(), theme)
            .key(menu_btn_key)
            .pin(None, Some(5.0), Some(6.0), None)
            .size(20.0, 20.0)
            .center()
            .radius(radius::S)
            .role("button")
            .label(format!("Actions for {title}"))
            .cursor(Cursor::Pointer)
            .hover_fill(theme.raised)
            .on_pressing_change(super::detail::pressing)
            .on_press(move |st: &mut State, _tx: &mut Tx| {
                st.open_session_menu(
                    btn_sid.clone(),
                    MenuAnchor::Key(btn_anchor_key.clone()),
                    Some(btn_anchor_key.clone()),
                );
            })
            .child(icons::view(&icons::MORE_HORIZONTAL, 13.0, theme.muted))
    });

    let hover_id = session.id.clone();
    let focus_id = session.id.clone();
    let sec_id = session.id.clone();
    let lp_id = session.id.clone();
    let sec_focus_key = row_key.clone();
    let lp_focus_key = row_key;
    let wrap_key = format!("sess-wrap-{}", session.id);
    let mut wrap = el().key(wrap_key);
    if super::detail::is_anchored_to(s, &session.id) {
        wrap = wrap.on_unmount(super::detail::row_gone);
    }

    wrap.w_full()
        .min_w(0.0)
        .on_hover_change(move |st: &mut State, hovered, tx| {
            if hovered {
                st.sidebar.hovered_session = Some(hover_id.clone());
                let hover_key = format!("sess-wrap-{hover_id}");
                if tx.is_hovered(&hover_key) {
                    super::detail::arm(
                        st,
                        &hover_id,
                        &hover_key,
                        super::detail::Trigger::Mouse,
                        tx,
                    );
                }
            } else if st.sidebar.hovered_session.as_deref() == Some(hover_id.as_str()) {
                st.sidebar.hovered_session = None;
                super::detail::leave(st, &hover_id, super::detail::Trigger::Mouse, tx);
            }
        })
        .on_focus_within_change(move |st: &mut State, focused, tx| {
            if focused {
                st.sidebar.focused_session = Some(focus_id.clone());
                st.sidebar.session_dialog_opener = None;
                if tx.focus_visible() {
                    let anchor = format!("sess-wrap-{focus_id}");
                    super::detail::arm(
                        st,
                        &focus_id,
                        &anchor,
                        super::detail::Trigger::Keyboard,
                        tx,
                    );
                }
            } else if st.sidebar.focused_session.as_deref() == Some(focus_id.as_str()) {
                st.sidebar.focused_session = None;
                super::detail::leave(st, &focus_id, super::detail::Trigger::Keyboard, tx);
            }
        })
        .on_secondary_press(move |st: &mut State, p, tx| {
            super::detail::close(st, tx);
            let ret = tx
                .focused()
                .map(str::to_owned)
                .or_else(|| Some(sec_focus_key.clone()));
            st.open_session_menu(sec_id.clone(), MenuAnchor::Point([p.x, p.y]), ret);
        })
        .long_press_pointer_kinds([PointerKind::Touch])
        .on_long_press(move |st: &mut State, p, tx| {
            let ret = tx
                .focused()
                .map(str::to_owned)
                .or_else(|| Some(lp_focus_key.clone()));
            st.open_session_menu(lp_id.clone(), MenuAnchor::Point([p.x, p.y]), ret);
        })
        .child(inner)
        .children(menu_btn)
}

pub fn worktree_row_el(s: &State, node: &WorkspaceNode, cx: &Ctx<'_>) -> El {
    let branch = node
        .workspace
        .git
        .as_ref()
        .map(|g| g.branch.as_deref().unwrap_or("detached"));
    let latest = latest_session(node);
    let id = node.workspace.id.clone();
    let drafting = s
        .new_session_target()
        .is_some_and(|t| t.workspace_id.as_deref() == Some(id.as_str()));
    let selected = drafting
        || s.new_session_target().is_none()
            && s.managed_session_id()
                .is_some_and(|open| latest.as_deref() == Some(open))
            && node.workspace.kind != crate::model::sidebar::types::WorkspaceKind::Primary;
    let on_press = Some(workspace_opener(node));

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
