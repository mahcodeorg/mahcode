//! The view: app state, what it asks the loader for, and the window's layout.

mod activity;
pub mod app_settings;
pub mod automations;
mod chat;
mod composer;
pub mod composer_attachments;
pub mod gallery;
pub mod kit;
mod live;
pub mod memories;
mod models;
pub mod overview;
pub mod preferences;
pub mod process_log;
mod send;
pub mod servers;
pub mod sidebar;
mod state;
pub(crate) use state::Role;
pub mod status_bar;
pub mod time;
pub mod transcript;
pub mod viewer;
mod waiting_banner;

use std::rc::Rc;

use rune::{Align, Color, Cx, El, Tx, col, el, row, text};

use crate::model::types::Bot;

pub use kit::Theme;
pub use state::{
    ActivePage, AddServerOutcome, Attention, Chat, PairStep, PairingFlow, RELAY_NOT_REMEMBERED,
    Reply, Request, State, Switch, SwitchOutcome, TOKEN_KEYCHAIN_SAVE_ERROR, TOKEN_NOT_REMEMBERED,
    TokenEdit, UpdateServerOutcome, default_device_name, pairing_platform, token_read_error,
};

/// Below this window width the list and the chat take turns.
pub const NARROW: f32 = 700.0;

/// Key for the shared 1-second elapsed-time timer.
pub const CLOCK_WAKE: rune::WakeKey = rune::WakeKey::new(0x636c_6f63_6b31_u64);
/// Key for removing closed compaction card slots after `slide_in` settles.
const COMPACTION_HIDE_WAKE: rune::WakeKey = rune::WakeKey::new(0x636d_7068_6964_u64);

/// The frame hook: what happens with time alone.
pub fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let mut dirty = s.sync_server_error();
    dirty |= s.expire_toast(clock, tx);
    dirty |= s.diff_ui.poll(clock);
    dirty |= s.poll_compaction_live(clock, tx);
    dirty |= s.poll_memories_search(clock, tx);
    dirty |= process_log::poll(s, clock, tx);
    dirty |= viewer::poll(s, clock, tx);
    dirty |= transcript::rail::poll(s, clock, tx);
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
    } else {
        s.next_clock_at = None;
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

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = s.dark.unwrap_or_else(|| cx.env().system_dark);
    let reduced_motion = cx.is_reduced_motion();
    let mut theme = Theme::with_font_size(dark, s.app_prefs.font_size);
    theme.avatar_motion = !reduced_motion && (cx.window_focused() || rune::is_headless());
    let theme = Rc::new(theme);
    let (width, height) = cx.window_size();
    let narrow = width < NARROW;
    let strip_h = titlebar_strip_height(cx);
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
    let root = col()
        .w_full()
        .h_full()
        .fill(theme.canvas)
        .on_window_focus(|s: &mut State, focused, _| s.set_focused(focused))
        .on_key_preview(|s: &mut State, ev, _| {
            if app_settings::panels::is_toggle_sidebar_shortcut(&ev.key, ev.mods) {
                s.toggle_panel_sidebar_open();
                return true;
            }
            s.handle_server_shortcut(ev)
        });

    if !s.bots_loaded {
        let bar_wrap = row().w_full().justify_center().child(
            col()
                .w_full()
                .max_w(sidebar::WIDTH)
                .child(servers::bar::view(s, &theme, narrow, reduced_motion)),
        );
        let mut root = root
            .children(make_strip())
            .children(servers::auth_notice(s, &theme))
            .child(bar_wrap)
            .child(
                col()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .child(match &s.bots_error {
                        Some(error) => unreachable(&theme, &s.server_address(), error),
                        None => kit::centered_note(&theme, "Connecting to mahcode…", ""),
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
    let place = overview::place(width, narrow);
    // The status bar floats over the room [`status_bar::slot`] keeps at the bottom: nothing the
    // window lays out may reach into it.
    let status_h = if status_bar::slot(s, width).is_some() {
        status_bar::HEIGHT
    } else {
        0.0
    };
    let content_h = height - strip_h - status_h;
    let body = if narrow {
        let inner = if s.active_page == ActivePage::Automations {
            automations::view(s, &theme, width, true)
        } else if s.active_page == ActivePage::Memories {
            memories::view(s, &theme, true, reduced_motion)
        } else {
            match s.bot() {
                Some(bot) if s.overview.open_in(place) => {
                    let max_h = content_h - overview::HEADER - 2.0 * overview::MARGIN;
                    overview::panel(s, bot, &theme, place, reduced_motion, max_h)
                }
                None if s.managed.is_none() => {
                    sidebar::view(s, &theme, true, cx.hover_none(), reduced_motion)
                }
                bot => main_pane(s, bot, &theme, true, place, reduced_motion),
            }
        };
        col()
            .w_full()
            .h_full()
            .children(make_strip())
            .child(col().w_full().grow(1.0).min_h(0.0).child(inner))
    } else {
        let bot = s.bot();
        let main = if s.active_page == ActivePage::Automations {
            automations::view(s, &theme, width, false)
        } else if s.active_page == ActivePage::Memories {
            memories::view(s, &theme, false, reduced_motion)
        } else if bot.is_some() || s.managed.is_some() {
            main_pane(s, bot, &theme, false, place, reduced_motion)
        } else {
            kit::centered_note(
                &theme,
                if s.bots.is_empty() {
                    "No bots yet"
                } else {
                    "Pick a bot"
                },
                if s.bots.is_empty() {
                    "Create one in the mahcode web app and it shows up here."
                } else {
                    "Its chat opens here."
                },
            )
        };
        let mut centre = row().key("main").grow(1.0).min_w(0.0).h_full().child(
            col()
                .key("main-pane-wrap")
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .child(main),
        );
        if s.active_page == ActivePage::Chat
            && let Some(bot) = s.bot()
            && s.overview.open_in(place)
        {
            let max_h = content_h - overview::HEADER - 2.0 * overview::MARGIN;
            // The card floats over the centre, at the top right; it takes no width from the chat.
            let card = overview::panel(s, bot, &theme, place, reduced_motion, max_h).pin(
                None,
                Some(overview::HEADER + overview::MARGIN),
                Some(overview::MARGIN),
                None,
            );
            centre = centre.child(match place {
                overview::Place::Over => over_chat(card),
                _ => card,
            });
        }
        let show_sidebar = app_settings::panels::sidebar_visible(&s.app_prefs, true);
        let sidebar_view =
            show_sidebar.then(|| sidebar::view(s, &theme, false, cx.hover_none(), reduced_motion));
        if !show_sidebar {
            centre = centre.child(
                row()
                    .key("show-sidebar-wrap")
                    .pin(Some(kit::space::S), Some(kit::space::S), None, None)
                    .child(app_settings::panels::show_sidebar_button(
                        &theme,
                        State::toggle_panel_sidebar_open,
                    )),
            );
        }
        col()
            .w_full()
            .h_full()
            .children(make_strip())
            .child(
                row()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .children(sidebar_view)
                    .child(centre),
            )
            .children(status_bar::slot(s, width))
    };
    let mut root = root
        .child(body)
        .children(status_bar::view(s, &theme, width))
        .children(overview::dialogs(s, &theme, width, height, reduced_motion))
        .children(preferences::view(s, &theme, width, height))
        .children(preferences::overlays(s, &theme, width, height))
        .children(automations::overlays(s, &theme, width, height, narrow))
        .children(app_settings::view(s, &theme, width, height))
        .children(memories::overlays(s, &theme, width, height, narrow));
    if let Some(dialog) = sidebar::fork::dialog(s, &theme) {
        root = root.child(dialog);
        root = root.children(sidebar::fork::picker(s, &theme, width, height, narrow));
    }
    if let Some(menu) = sidebar::menu::overlay(s, &theme) {
        root = root.child(menu);
    }
    root = root.children(servers::overlays(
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
    if s.picker.open
        && let Some(chat_id) = s.chat_id()
        && !s.session_private(&chat_id)
        && !s.input_blocked(&chat_id)
    {
        // The picker is as wide as the message box it hangs from.
        let mut chat_width = width;
        if !narrow {
            chat_width -= app_settings::panels::sidebar_inset(&s.app_prefs, true, sidebar::WIDTH);
            if s.bot().is_some() {
                chat_width -= s.overview.inset(place);
            }
        }
        let margin = if narrow {
            kit::space::M
        } else {
            kit::space::XL
        };
        root = root.child(kit::picker::view(
            &theme,
            &s.picker,
            models::picker_data(s, s.session_model_ref(&chat_id)),
            models::picker_host(),
            kit::picker::Frame {
                anchor: composer::BOX,
                width: chat_width.min(chat::COLUMN) - 2.0 * margin,
                window_height: height,
                sheet: narrow,
            },
        ));
    }
    if let Some(dialog) = process_log::dialog(s, &theme, width, height, reduced_motion) {
        root = root.child(dialog);
    }
    if let Some(overlay) = viewer::view(s, &theme, width, height, cx.safe_area(), reduced_motion) {
        root = root.child(overlay);
    }
    root = root.children(status_bar::overlays(s, &theme, width, height, narrow));
    root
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
    let chat =
        bot.map(|bot| chat::view(s, bot, theme, narrow, place, reduced_motion).key("bot-chat"));
    // The strip takes its height from the chat below it, so the message box stays in the window.
    let around = |pane: El| {
        col()
            .w_full()
            .h_full()
            .min_h(0.0)
            .children(servers::auth_notice(s, theme))
            .child(pane)
    };
    let mut pane = col().w_full().grow(1.0).min_h(0.0);
    let Some(id) = &s.managed else {
        return around(pane.children(chat));
    };
    let session = overview::session_view::view(s, bot, id, theme, narrow, place, reduced_motion)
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
