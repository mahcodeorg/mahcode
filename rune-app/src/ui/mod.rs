//! The view: app state, what it asks the loader for, and the window's layout.

mod activity;
pub mod app_settings;
pub mod automations;
mod branch_picker;
mod chat;
mod combine;
mod composer;
mod composer_attach;
pub mod composer_attachments;
pub mod composer_menu;
mod copy;
pub mod draft;
pub(crate) mod file_download;
pub mod frame;
pub mod gallery;
pub mod handoff;
pub mod kit;
mod live;
pub mod memories;
mod model_switch;
mod models;
pub mod onboarding;
pub mod overview;
pub mod permission_picker;
pub mod preferences;
pub mod process_log;
mod prompts;
mod send;
pub mod servers;
pub mod session_card;
pub mod sidebar;
mod state;
pub mod subagent_overlay;
pub mod telemetry;
pub(crate) use state::Role;
pub mod status_bar;
pub mod tabs;
pub mod time;
pub mod transcript;
pub mod viewer;
mod waiting_banner;

use std::rc::Rc;

use rune::{Align, Color, Cx, El, Tx, col, el, row, text};

use crate::model::types::Bot;

pub use kit::Theme;
pub use state::{
    ActivePage, AddServerOutcome, Chat, ChildKind, ChildRef, PairStep, PairingFlow,
    PendingPermission, PendingQuestion, QuestionDraft, RELAY_NOT_REMEMBERED, Reply, Request, State,
    Switch, SwitchOutcome, TOKEN_KEYCHAIN_SAVE_ERROR, TOKEN_NOT_REMEMBERED, TokenEdit,
    UpdateServerOutcome, default_device_name, pairing_platform, token_read_error,
};

/// Below this window width the left menu is a drawer over the chat (the web's 900 px).
pub const NARROW: f32 = 900.0;

/// Key for the shared 1-second elapsed-time timer.
pub const CLOCK_WAKE: rune::WakeKey = rune::WakeKey::new(0x636c_6f63_6b31_u64);
/// Key for removing closed compaction card slots after `slide_in` settles.
const COMPACTION_HIDE_WAKE: rune::WakeKey = rune::WakeKey::new(0x636d_7068_6964_u64);
/// Key for debounced workspace layout PUTs.
pub const LAYOUT_SYNC_WAKE: rune::WakeKey = rune::WakeKey::new(0x6c61_7973_796e_u64);
/// Key for debounced `pinned_tabs` PUTs.
pub const PINNED_SYNC_WAKE: rune::WakeKey = rune::WakeKey::new(0x7069_6e73_796e_u64);

/// A hover card can have no focused element, so Escape is handled before key routing.
pub fn detail_key_capture(s: &mut State, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
    ev.key == rune::Key::Escape && sidebar::detail::close(s, tx)
}

/// The frame hook: what happens with time alone.
pub fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let mut dirty = s.sync_server_error();
    dirty |= s.expire_toast(clock, tx);
    dirty |= s.poll_copy(clock, tx);
    dirty |= s.diff_ui.poll(clock);
    dirty |= s.poll_compaction_live(clock, tx);
    dirty |= s.poll_memories_search(clock, tx);
    dirty |= s.poll_app_settings(clock, tx);
    dirty |= s.poll_onboarding(clock, tx);
    dirty |= s.poll_layout_sync(clock, tx);
    dirty |= s.poll_pinned_sync(clock, tx);
    dirty |= composer_menu::poll(s, clock, tx);
    // A menu that lost its button (lock, lost connection, another page) must not come back.
    if s.attach_menu.is_some() && !composer_attach::menu_shown(s) {
        s.attach_menu = None;
        dirty = true;
    }
    dirty |= process_log::poll(s, clock, tx);
    dirty |= viewer::poll(s, clock, tx);
    dirty |= s.poll_drawer(clock, tx);
    dirty |= sidebar::detail::poll(s, clock, tx);
    if s.drawer.window_width() >= NARROW && s.overview.sheet.is_mounted() {
        s.overview.sheet.close_now();
        dirty = true;
    }
    dirty |= s.overview.sheet.poll(clock, tx);
    dirty |= telemetry::poll(s, clock, tx);
    dirty |= transcript::rail::poll(s, clock, tx);
    dirty |= transcript::entrance::poll(s, clock, tx);
    dirty |= activity::poll(s, clock, tx);
    dirty |= s.poll_child_overlay(clock, tx);
    s.ask_summary();
    dirty |= s.sync_handoff();
    dirty |= s.sync_branches();
    dirty |= s.poll_switch_focus(tx);
    if s.overview.update_card.phase == overview::context_state::UpdatePhase::Done
        && s.overview.update_card.hide_at.is_none()
    {
        s.overview.update_card.hide_at = Some(clock + overview::context_state::DONE_SECS);
    }
    dirty |= s.overview.update_card.tick(clock);

    // Clean up closed compaction card slots once `slide_in` has finished collapsing.
    let active_compacting: Vec<String> = s
        .bots
        .iter()
        .filter(|b| b.compacting && !b.summarizing)
        .map(|b| b.session_id.clone())
        .collect();
    s.overview
        .compaction_hide_at
        .retain(|sid, _| !active_compacting.contains(sid));
    let mut next_hide: Option<f64> = None;
    let mut remove_sids = Vec::new();
    for sid in s.overview.compaction_was_running.iter() {
        if active_compacting.contains(sid) {
            continue;
        }
        let due = *s
            .overview
            .compaction_hide_at
            .entry(sid.clone())
            .or_insert_with(|| clock + f64::from(kit::SLIDE_SECS) + 0.05);
        if clock >= due {
            remove_sids.push(sid.clone());
        } else {
            next_hide = Some(next_hide.map_or(due, |n| n.min(due)));
        }
    }
    if !remove_sids.is_empty() {
        for sid in remove_sids {
            s.overview.compaction_was_running.remove(&sid);
            s.overview.compaction_last.remove(&sid);
            s.overview.compaction_hide_at.remove(&sid);
        }
        dirty = true;
    }
    if let Some(due) = next_hide {
        tx.wake_at_key(COMPACTION_HIDE_WAKE, due);
    }

    // One 1-second timer runs only while a running elapsed clock is on screen.
    if s.has_running_clock() {
        match s.next_clock_at {
            Some(due) if clock >= due => {
                s.clock_tick = s.clock_tick.wrapping_add(1);
                let next = due + 1.0;
                let next = if next <= clock { clock + 1.0 } else { next };
                s.next_clock_at = Some(next);
                tx.wake_at_key(CLOCK_WAKE, next);
                dirty = true;
            }
            Some(due) => {
                tx.wake_at_key(CLOCK_WAKE, due);
            }
            None => {
                let next = clock + 1.0;
                s.next_clock_at = Some(next);
                tx.wake_at_key(CLOCK_WAKE, next);
            }
        }
    } else if s.next_clock_at.take().is_some() {
        tx.cancel_wake(CLOCK_WAKE);
    }
    dirty
}

/// Height of the macOS traffic-light strip when the traffic lights sit over the content.
/// Derived from Rune's traffic-light metrics with equal top and bottom margin, and `0.0`
/// in full screen or on platforms without overlaid traffic lights.
fn titlebar_strip_height(cx: &Cx<State>) -> f32 {
    if cx.titlebar_inset() <= 0.0 {
        return 0.0;
    }
    rune::Chrome::DEFAULT
        .traffic_light_rects()
        .map_or(0.0, |lights| {
            lights.iter().map(|r| 2.0 * r[1] + r[3]).fold(0.0, f32::max)
        })
}

/// Room above a column that runs the full window height, for the Mac's window buttons; it drags
/// the window like the bar beside it.
fn titlebar_room(key: &'static str, height: f32, theme: &Theme) -> Option<El> {
    (height > 0.0).then(|| {
        row()
            .key(key)
            .w_full()
            .h(height)
            .shrink_by(0.0)
            .fill(theme.panel)
            .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
            .window_drag()
    })
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = s.dark.unwrap_or_else(|| cx.env().system_dark);
    let reduced_motion = cx.is_reduced_motion();
    let mut theme = Theme::with_font_scale(dark, s.app_prefs.font_size, cx.system_text_scale());
    theme.avatar_motion = !reduced_motion && (cx.window_focused() || rune::is_headless());
    let (width, height) = cx.window_size();
    let narrow = width < NARROW;
    let strip_h = titlebar_strip_height(cx);
    let [safe_top, safe_right, safe_bottom, safe_left] = cx.safe_area();
    theme.insets = kit::Insets {
        top: safe_top,
        strip_top: (safe_top - strip_h).max(0.0),
        right: safe_right,
        bottom: safe_bottom,
        left: safe_left,
        keyboard: cx.keyboard_inset(),
    };
    let theme = Rc::new(theme);
    let make_strip = || {
        (strip_h > 0.0).then(|| {
            row()
                .key("titlebar-strip")
                .w_full()
                .h(strip_h)
                .fill(theme.panel)
                .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
                .window_drag()
        })
    };
    if s.bots_loaded && s.onboarding.open {
        return onboarding::view(s, &theme, width, height, strip_h, reduced_motion)
            .child(file_download::share_anchor(width, height));
    }
    let mut root = col()
        .w_full()
        .h_full()
        .fill(theme.canvas)
        .on_window_focus(|s: &mut State, focused, tx| {
            if !focused {
                sidebar::detail::close(s, tx);
            }
            s.set_focused(focused);
        })
        .on_key_preview(move |s: &mut State, ev, tx| {
            if ev.key == rune::Key::Escape
                && !s.child_stack.is_empty()
                && s.viewer.is_none()
                && !s.app_settings.open
                && !s.picker.open
                && !s.permission_picker.open
                && s.composer_more.is_none()
                && s.attach_menu.is_none()
                && s.process_log.is_none()
                && s.sidebar.menu.is_none()
                && s.sidebar.session_menu.is_none()
                && s.tab_ui.menu.is_none()
                && !s.tab_ui.new_menu
                && !s.sidebar.options_open
                && s.sidebar.bot_dialog.is_none()
                && s.sidebar.session_dialog.is_none()
                && s.sidebar.space_menu.is_none()
                && s.sidebar.space_dialog.is_none()
                && s.sidebar.workspace_dialog.is_none()
                && s.sidebar.project_dialog.is_none()
                && s.overview.deleting.is_none()
                && s.session_card.file.is_none()
                && !s.session_card.menu_open
            {
                s.pop_child_overlay(tx);
                return true;
            }
            if ev.key == rune::Key::Escape && s.drawer.is_open() && !s.overlay_open() {
                s.back_drawer(tx);
                return true;
            }
            if (ev.mods.cmd || ev.mods.ctrl)
                && !ev.mods.alt
                && !ev.mods.shift
                && matches!(&ev.key, rune::Key::Text(c) if c.eq_ignore_ascii_case("i"))
                && s.active_page == ActivePage::Chat
                && s.chat_id().is_some()
            {
                s.toggle_telemetry();
                return true;
            }
            if app_settings::panels::is_toggle_sidebar_shortcut(&ev.key, ev.mods) {
                s.toggle_panel_sidebar_open();
                return true;
            }
            if !narrow && !s.overlay_open() && s.handle_tab_shortcut(&ev.key, ev.mods) {
                return true;
            }
            s.handle_server_shortcut(ev)
        });
    root = root.child(file_download::share_anchor(width, height));
    if s.sidebar.resize_drag.is_some() {
        root = root.cursor(rune::Cursor::ResizeColumn);
    }

    if !s.bots_loaded {
        let show_welcome =
            crate::app_entry::should_open_pairing_on_start(cfg!(target_os = "android"), &s.servers);
        let auth_strip = (!show_welcome)
            .then(|| servers::auth_notice(s, &theme))
            .flatten();
        let has_auth = auth_strip.is_some();
        let auth_strip = auth_strip.map(|n| {
            col()
                .w_full()
                .pt(theme.insets.strip_top)
                .pl(theme.insets.left)
                .pr(theme.insets.right)
                .child(n)
        });
        let bar_wrap = (!show_welcome).then(|| {
            row()
                .w_full()
                .pt(if has_auth {
                    0.0
                } else {
                    theme.insets.strip_top
                })
                .pl(theme.insets.left)
                .pr(theme.insets.right)
                .justify_center()
                .child(
                    col()
                        .w_full()
                        .max_w(sidebar::WIDTH)
                        .child(servers::bar::view(s, &theme, narrow, reduced_motion)),
                )
        });
        let top_pad = if show_welcome {
            theme.insets.strip_top
        } else {
            0.0
        };
        let mut root = root
            .children(make_strip())
            .children(auth_strip)
            .children(bar_wrap)
            .child(
                col()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .pt(top_pad)
                    .pl(theme.insets.left)
                    .pr(theme.insets.right)
                    .pb(theme.insets.bottom_or_keyboard())
                    .child(if show_welcome {
                        servers::welcome::view(&theme)
                    } else {
                        match &s.bots_error {
                            Some(error) => unreachable(&theme, &s.server_address(), error),
                            None => kit::loading_pane(
                                &theme,
                                "app-connecting",
                                "Connecting to mahcode…",
                                !theme.avatar_motion,
                            ),
                        }
                    }),
            )
            .children(servers::overlays(
                s,
                &theme,
                width,
                height,
                narrow,
                reduced_motion,
            ));
        if let Some(toast) = &s.toast {
            root = root.child(kit::toast_layer(&theme, toast, |st: &mut State| {
                st.dismiss_toast();
            }));
        }
        return root;
    }
    let rail_w = if narrow { 0.0 } else { frame::rail::WIDTH };
    let show_sidebar = app_settings::panels::sidebar_visible(&s.app_prefs, true);
    let sidebar_w = s.sidebar_width(width);
    let content_w = (width - theme.insets.left - theme.insets.right).max(0.0);
    let place = overview::place_in_window_with_sidebar(content_w, narrow, show_sidebar, sidebar_w);
    // The status bar (and wide bottom safe area) floats over the room [`status_bar::slot`] keeps
    // at the bottom: nothing the window lays out may reach into it.
    let status_h = if narrow || theme.insets.keyboard > 0.0 {
        0.0
    } else {
        let bar = if s.sidebar.store.ui_state.prefs.panels.status_bar_visible {
            status_bar::HEIGHT
        } else {
            0.0
        };
        bar + theme.insets.bottom
    };
    // What lies under the top bar: on a phone the Mac's strip, on a wide window the header bar.
    let top_h = if narrow {
        strip_h
    } else {
        strip_h.max(frame::header_bar::HEIGHT)
    };
    let content_h = height - top_h - status_h;
    s.drawer.observe(width, reduced_motion);
    let body = if narrow {
        let inner = if s.new_session_target().is_some() {
            draft::view(s, &theme, true)
        } else if s.active_page == ActivePage::Automations {
            frame::drawer::swipe_zone(automations::view(s, &theme, width, true))
        } else if s.active_page == ActivePage::Memories {
            frame::drawer::swipe_zone(memories::view(s, &theme, true, reduced_motion))
        } else {
            match s.bot() {
                None if s.managed_session_id().is_none() => phone_empty(s, &theme),
                bot => main_pane(s, bot, &theme, true, place, reduced_motion),
            }
        };
        let overview_sheet = (s.active_page == ActivePage::Chat && s.overview.sheet.is_mounted())
            .then(|| {
                let max_h = kit::sheet::max_height(height, &theme) - kit::sheet::GRABBER_HEIGHT;
                let (label, panel) = match session_card::session_in_front(s) {
                    Some(id) => (
                        "Session overview",
                        session_card::view(s, id, &theme, place, reduced_motion, max_h),
                    ),
                    None => (
                        "Bot overview",
                        overview::panel(s, s.bot()?, &theme, place, reduced_motion, max_h),
                    ),
                };
                Some((label, panel))
            })
            .flatten()
            .and_then(|(label, panel)| {
                kit::sheet::view(
                    &s.overview.sheet,
                    &theme,
                    "overview-sheet",
                    label,
                    strip_h,
                    panel,
                    |s: &mut State| s.overview.sheet.close_now(),
                    move |s: &mut State, drag, tx| {
                        s.overview.sheet.on_drag(drag, tx, reduced_motion);
                    },
                )
            });
        let telemetry_sheet = (s.active_page == ActivePage::Chat)
            .then(|| telemetry::sheet(s, &theme, height, strip_h, reduced_motion))
            .flatten();
        let content = col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .pl(theme.insets.left)
            .pr(theme.insets.right)
            .child({
                // Behind the open drawer or sheet the chat takes no keys or presses. Not while
                // it moves: a finger that holds it must not be let go of.
                let chat = col().w_full().h_full().child(inner);
                if s.drawer.covers_chat()
                    || s.overview.sheet.is_open()
                    || s.telemetry.sheet.is_open()
                {
                    chat.inert()
                } else {
                    chat
                }
            });
        // The left menu and bottom sheets cover the whole window while open or moving: from the
        // top edge down, the Mac's strip and horizontal safe-area insets included.
        let menu = s
            .drawer
            .is_mounted()
            .then(|| sidebar::view(s, &theme, true, cx.hover_none(), reduced_motion));
        col()
            .w_full()
            .h_full()
            .children(make_strip())
            .child(content)
            .children(overview_sheet)
            .children(telemetry_sheet)
            .children(menu.and_then(|menu| {
                frame::drawer::layer(s, &theme, width, strip_h.max(safe_top), menu)
            }))
    } else {
        let bot = s.bot();
        let main = if s.new_session_target().is_some() {
            draft::view(s, &theme, false)
        } else if s.active_page == ActivePage::Automations {
            automations::view(s, &theme, width, false)
        } else if s.active_page == ActivePage::Memories {
            memories::view(s, &theme, false, reduced_motion)
        } else if s
            .focused_tab_kind()
            .is_some_and(|k| k != crate::model::layout::TabKind::Session)
        {
            kit::centered_note(&theme, "Unsupported tab", "").key("unsupported-tab-pane")
        } else if bot.is_some() || s.managed_session_id().is_some() {
            main_pane(s, bot, &theme, false, place, reduced_motion)
        } else {
            draft::empty::view(s, &theme)
        };
        let mut centre = row().key("main").grow(1.0).min_w(0.0).min_h(0.0).child(
            col()
                .key("main-pane-wrap")
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .child(main),
        );
        if s.active_page == ActivePage::Chat {
            let session = session_card::session_in_front(s);
            let bot = s.bot().filter(|_| session.is_none());
            let target = session.or(bot.map(|b| b.session_id.as_str()));
            if let Some(target) = target {
                // Drawn before the popover so the open card sits above the opener.
                centre = centre.children(session_card::opener(
                    s,
                    &theme,
                    place,
                    bot,
                    target,
                    reduced_motion,
                ));
                // The telemetry popover hangs where the web's anchor is.
                if tabs::shows_strip(s, narrow) {
                    centre = centre.child(el().key("telemetry-chip").size(0.0, 0.0).pin(
                        None,
                        Some(12.0),
                        Some(24.0),
                        None,
                    ));
                }
            }
            if s.overview.open_in(place) {
                // A popover hangs under its opener, which stays in sight.
                let (top, right) = match place {
                    overview::Place::Over => (session_card::OVER_TOP, session_card::OPENER_EDGE),
                    _ => (overview::MARGIN, overview::MARGIN),
                };
                let max_h = content_h - top - overview::MARGIN;
                // The card floats over the centre, at the top right; it takes no width from the
                // chat.
                let card = match (session, bot) {
                    (Some(id), _) => Some(session_card::view(
                        s,
                        id,
                        &theme,
                        place,
                        reduced_motion,
                        max_h,
                    )),
                    (None, Some(bot)) => Some(overview::panel(
                        s,
                        bot,
                        &theme,
                        place,
                        reduced_motion,
                        max_h,
                    )),
                    (None, None) => None,
                };
                if let Some(card) = card {
                    let card = card.pin(None, Some(top), Some(right), None);
                    centre = centre.child(match place {
                        overview::Place::Over => over_chat(card),
                        _ => card,
                    });
                }
            }
        }
        let (title, subtitle) = window_title(s);
        let wide_top = safe_top;
        let bar_h = strip_h.max(frame::header_bar::HEIGHT) + wide_top;
        // The rail and the menu run the full height of the window; on a Mac the traffic lights
        // sit over their top-left corner, so they start below a bar's height of room. On tablets
        // or landscape phones with a top safe area, they start below `safe_top`.
        let lights_room = if strip_h > 0.0 { bar_h } else { wide_top };
        let left_of_bar = frame::rail::WIDTH + if show_sidebar { sidebar_w } else { 0.0 };
        let bar_inset = (cx.titlebar_inset() - left_of_bar).max(0.0);
        let header = if tabs::shows_strip(s, narrow) {
            tabs::strip::view(
                s,
                cx,
                &theme,
                tabs::strip::StripBar {
                    sidebar_open: show_sidebar,
                    inset: bar_inset,
                    top_inset: wide_top,
                    height: bar_h,
                },
            )
        } else {
            frame::header_bar::view(
                s,
                &theme,
                frame::header_bar::Bar {
                    title: &title,
                    subtitle: subtitle.as_deref(),
                    sidebar_open: show_sidebar,
                    inset: bar_inset,
                    top_inset: wide_top,
                    height: bar_h,
                },
            )
        };
        let sidebar_view = show_sidebar.then(|| {
            el().key("sidebar-column")
                .w(sidebar_w)
                .h_full()
                .shrink_by(0.0)
                .child(
                    col()
                        .w_full()
                        .h_full()
                        .fill(theme.panel)
                        .children(titlebar_room("sidebar-titlebar", lights_room, &theme))
                        .child(
                            sidebar::view(s, &theme, false, cx.hover_none(), reduced_motion)
                                .grow(1.0)
                                .min_h(0.0),
                        ),
                )
                .child(sidebar::resizer::view(s, &theme, sidebar_w, width))
        });
        let chat_column = col()
            .key("chat-column")
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .child(header)
            .child(centre);
        col()
            .w_full()
            .h_full()
            .child(
                row()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .pl(theme.insets.left)
                    .pr(theme.insets.right)
                    // Rail and menu come first in tree/Tab order, but paint after the chat
                    // (`paint_order(1)`) so the menu's scroll area and footer stay in the lower
                    // draw batches and a live change in the status bar never dirties the top.
                    .child(
                        row()
                            .key("frame-left")
                            .h_full()
                            .shrink_by(0.0)
                            .paint_order(1)
                            .child(frame::rail::view(s, &theme, lights_room))
                            .children(sidebar_view),
                    )
                    .child(chat_column),
            )
            .children(status_bar::slot(
                s,
                width,
                theme.insets.bottom,
                theme.insets.keyboard,
            ))
    };
    let mut root = root
        .child(body)
        .children(status_bar::view(s, &theme, width))
        .children(overview::dialogs(s, &theme, width, height, reduced_motion))
        .children(session_card::dialog(s, &theme, narrow, reduced_motion))
        .children(preferences::view(s, &theme, width, height))
        .children(preferences::overlays(s, &theme, width, height))
        .children(automations::overlays(s, &theme, width, height, narrow))
        .children(app_settings::view(s, &theme, width, height))
        .children(memories::overlays(s, &theme, width, height, narrow));
    if let Some(dialog) = sidebar::bot_dialog::dialog(s, &theme, reduced_motion) {
        root = root.child(dialog);
        root = root.children(sidebar::bot_dialog::picker(
            s, &theme, width, height, narrow,
        ));
    }
    root = root
        .children(combine::dialog(s, &theme, narrow))
        .children(handoff::dialog::view(s, &theme, narrow))
        .children(handoff::dialog::list(s, &theme, (width, height), narrow));
    if let Some(dialog) = sidebar::session_dialogs::dialog(s, &theme, narrow) {
        root = root.child(dialog);
    }
    root = root.children(sidebar::space_dialogs::dialog(
        s,
        &theme,
        narrow,
        reduced_motion,
    ));
    root = root
        .children(sidebar::new_workspace::dialog(s, &theme, reduced_motion))
        .children(sidebar::new_workspace::menu(s, &theme))
        .children(sidebar::new_project::dialog(
            s,
            &theme,
            reduced_motion,
            narrow,
        ));
    if let Some(menu) = sidebar::menu::overlay(s, &theme) {
        root = root.child(menu);
    }
    if let Some(menu) = sidebar::session_menu::overlay(s, &theme) {
        root = root.child(menu);
    }
    root = root.children(sidebar::space_menu::overlay(s, &theme));
    if let Some(tab_menu) = tabs::menu::overlay(s, &theme, width, height) {
        root = root.child(tab_menu);
    }
    root = root.children(session_card::menu(s, &theme, place));
    root = root.children(sidebar::empty::project_menu(s, &theme));
    root = root.children(draft::tab::menu(s, &theme));
    if let Some(opts) = sidebar::options::overlay(s, &theme, width, height) {
        root = root.child(opts);
    }
    root = root.children(servers::overlays(
        s,
        &theme,
        width,
        height,
        narrow,
        reduced_motion,
    ));
    if let Some(result) = combine::toast(s, &theme) {
        root = root.child(result);
    } else if let Some(toast) = &s.toast {
        root = root.child(kit::toast_layer(&theme, toast, |st: &mut State| {
            st.dismiss_toast();
        }));
    }
    // What the picker chooses for: the shown draft, else the open chat.
    let mut chat_width = (width - theme.insets.left - theme.insets.right).max(0.0);
    if !narrow {
        chat_width -= rail_w + app_settings::panels::sidebar_inset(&s.app_prefs, true, sidebar_w);
        if session_card::session_in_front(s).is_some() {
            chat_width -= session_card::inset(s, place);
        } else if s.bot().is_some() && s.active_page == ActivePage::Chat {
            chat_width -= s.overview.inset(place);
        }
    }
    let margin = if narrow {
        kit::space::M
    } else {
        kit::space::XL
    };
    let composer_box_width = chat_width.min(chat::COLUMN) - 2.0 * margin;
    if let Some(menu) = composer_menu::view(s, &theme, composer_box_width, height, narrow) {
        root = root.child(menu);
    }
    let picked = if s.new_session_target().is_some() {
        Some(s.draft_model())
    } else {
        s.chat_id()
            .filter(|id| !s.session_private(id) && !s.input_blocked(id))
            .map(|id| s.session_model(&id))
    };
    if s.picker.open
        && let Some(value) = picked
    {
        // The picker is as wide as the message box it hangs from.
        root = root.child(kit::picker::view(
            &theme,
            &s.picker,
            models::picker_data(s, value.as_deref()),
            models::picker_host(),
            kit::picker::Frame {
                anchor: composer::BOX,
                width: composer_box_width,
                window_height: height,
                sheet: narrow,
            },
        ));
    }
    if let Some(perm_popover) = permission_picker::view(s, &theme, (width, height), width < 640.0) {
        root = root.child(perm_popover);
    }
    root = root.children(composer::more_menu(s, &theme));
    root = root.children(composer_attach::menu(s, &theme));
    let compact = composer::compact_toolbar(s);
    let anchor = if compact {
        composer::MORE
    } else {
        branch_picker::TRIGGER
    };
    root = root.children(branch_picker::view(
        s,
        &theme,
        anchor,
        (width, height),
        width < 640.0,
    ));
    if s.active_page == ActivePage::Chat
        && !s.overlay_open()
        && let Some(popover) = telemetry::popover(s, &theme, height, reduced_motion)
    {
        root = root.child(popover);
    }
    if let Some(overlay) = subagent_overlay::view(s, &theme, width, height, narrow, reduced_motion)
    {
        root = root.child(overlay);
    }
    if let Some(dialog) = process_log::dialog(s, &theme, width, height, reduced_motion) {
        root = root.child(dialog);
    }
    if let Some(overlay) = viewer::view(s, &theme, width, height, cx.safe_area(), reduced_motion) {
        root = root.child(overlay);
    }
    root = root.children(status_bar::overlays(s, &theme, width, height, narrow));
    root.children(sidebar::detail::view(s, &theme, cx))
}

/// A phone with nothing open: the menu button over the empty pane.
fn phone_empty(s: &State, theme: &Rc<Theme>) -> El {
    col()
        .w_full()
        .h_full()
        .child(frame::chat_bar::empty(theme, "mahcode"))
        .child(
            frame::drawer::swipe_zone(col().w_full().grow(1.0).min_h(0.0))
                .child(draft::empty::view(s, theme)),
        )
}

/// The header bar's title and subtitle (`WorkspaceInner.tsx`).
fn window_title(s: &State) -> (String, Option<String>) {
    match s.active_page {
        ActivePage::Automations => return ("Automations".to_owned(), None),
        ActivePage::Memories => return ("Memories".to_owned(), None),
        ActivePage::NewSession => return ("New session".to_owned(), None),
        ActivePage::Chat => {}
    }
    let branch = |id: &str| s.chats.get(id)?.git.as_ref()?.current_branch.clone();
    if let Some(id) = s.managed_session_id() {
        let title = s
            .overview
            .store
            .session(id)
            .map_or_else(|| "Session".to_owned(), |x| x.label());
        return (title, branch(id));
    }
    match s.bot() {
        Some(bot) => (bot.name.clone(), branch(&bot.session_id)),
        None => (
            crate::model::server_rows::server_rows(s)
                .into_iter()
                .find(|r| r.active)
                .map_or_else(|| s.source_name.clone(), |r| r.name),
            None,
        ),
    }
}

/// The bot's chat, with an open session in front of it; a session can also be open with no bot.
/// The chat stays laid out underneath, out of reach, so it is where it was left on the way back.
fn main_pane(
    s: &State,
    bot: Option<&Bot>,
    theme: &Rc<Theme>,
    narrow: bool,
    place: overview::Place,
    reduced_motion: bool,
) -> El {
    let notice = servers::auth_notice(s, theme);
    let pane_theme = if narrow && notice.is_some() && theme.insets.strip_top > 0.0 {
        let mut t = (**theme).clone();
        t.insets.strip_top = 0.0;
        Rc::new(t)
    } else {
        theme.clone()
    };
    let chat = bot
        .map(|bot| chat::view(s, bot, &pane_theme, narrow, place, reduced_motion).key("bot-chat"));
    // On a phone, the auth notice sits above the phone header, so it takes the top safe area
    // instead of the header below it.
    let notice = notice.map(|n| {
        if narrow && theme.insets.strip_top > 0.0 {
            col().w_full().pt(theme.insets.strip_top).child(n)
        } else {
            n
        }
    });
    // The strip takes its height from the chat below it, so the message box stays in the window.
    let around = |pane: El| {
        col()
            .w_full()
            .h_full()
            .min_h(0.0)
            .children(notice)
            .child(pane)
    };
    let mut pane = col().w_full().grow(1.0).min_h(0.0);
    let Some(id) = s.managed_session_id() else {
        return around(pane.children(chat));
    };
    let session =
        overview::session_view::view(s, bot, id, &pane_theme, narrow, place, reduced_motion)
            .w_full()
            .h_full()
            .fill(theme.canvas);
    around(match chat {
        Some(chat) => {
            pane = pane.child(chat.inert());
            pane.child(session.absolute(0.0, 0.0))
        }
        None => pane.child(session),
    })
}

/// The panel over the chat's right edge; a press beside the card closes it.
fn over_chat(panel: El) -> El {
    row()
        .key("overview-over")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .child(panel.modal(true, |s: &mut State| {
            s.overview.set_open(overview::Place::Over, false);
        }))
}

/// The daemon did not answer; the loader keeps trying.
fn unreachable(theme: &Theme, source: &str, error: &str) -> El {
    let line = |s: String, size: f32, color: Color| {
        text(s)
            .font(theme.text(size, 400.0))
            .color(color)
            .wrap()
            .w_full()
            .max_w(440.0)
            .align(Align::Center)
    };
    col()
        .key("unreachable")
        .w_full()
        .h_full()
        .center()
        .gap(kit::space::M)
        .padding(kit::space::XL)
        .child(kit::dot(theme.danger, 10.0))
        .child(
            text("Cannot reach mahcode")
                .font(theme.text(kit::size::TITLE, 600.0))
                .color(theme.fg),
        )
        .child(line(
            format!("Nothing answered at {source}. Trying again every few seconds."),
            kit::size::CARD,
            theme.muted,
        ))
        .child(line(error.to_owned(), kit::size::SMALL, theme.faint))
        .child(el().h(kit::space::XS))
        .child(kit::button(theme, "retry", "Try now", State::retry))
}
