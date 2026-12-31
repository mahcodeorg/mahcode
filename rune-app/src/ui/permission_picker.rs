//! Permission mode picker: flat radio rows in Bot Settings → General for a bot's session, and
//! the trigger button and popover on a non-bot session's overview card (`PermissionModePicker.tsx`).

use rune::{Align, El, Key, KeyEvent, ScrollSpec, Tx, col, el, row, text};

use super::State;
use super::kit::{Popover, Theme, ToastTone, focusable, icons, popover, radius, size, space};
use crate::model::permissions::{
    DEFAULT_PERMISSION_MODE, PermissionMode, SessionPermissionInfo, draft_permission_modes,
};
use crate::ui::state::Request;

pub(super) struct PendingPermission {
    seq: u64,
    confirmed: SessionPermissionInfo,
}

pub const PERMISSION_BTN: &str = "permission-mode";
pub const PERMISSION_POPOVER: &str = "permission-mode-popover";

#[derive(Default)]
pub struct PermissionPickerState {
    pub open: bool,
    pub active: usize,
    /// Headless snapshots browse the fixture's options without a live socket.
    pub(crate) preview: bool,
}

impl PermissionPickerState {
    pub(super) fn connected(&self, online: bool, lost: bool) -> bool {
        self.preview || (online && !lost)
    }
}

fn option_key(idx: usize) -> String {
    if idx == 0 {
        "permission-opt-default".to_owned()
    } else {
        format!("permission-opt-{}", idx - 1)
    }
}

fn mode_icon(theme: &Theme, mode: PermissionMode, icon_size: f32, disabled: bool) -> El {
    let icon = match mode {
        PermissionMode::FullAccess => &icons::SHIELD_ALERT,
        PermissionMode::AcceptEdits => &icons::FILE_PEN_LINE,
        PermissionMode::Ask => &icons::HAND,
    };
    let base = if mode.is_full_access() {
        theme.warn
    } else {
        theme.muted
    };
    let color = if disabled { base.alpha(0.4) } else { base };
    icons::view(icon, icon_size, color)
}

/// The trigger button in the composer's leading toolbar.
pub fn button(
    theme: &Theme,
    value: Option<PermissionMode>,
    effective: PermissionMode,
    disabled: bool,
    on_press: fn(&mut State, &mut Tx),
) -> El {
    let current = value.unwrap_or(effective);
    let label = match value {
        None => format!("Default ({})", effective.label()),
        Some(mode) => mode.label().to_owned(),
    };
    let base = if current.is_full_access() {
        theme.warn
    } else {
        theme.muted
    };
    let fg = if disabled { base.alpha(0.4) } else { base };
    let chip = row()
        .key(PERMISSION_BTN)
        .h(32.0)
        .shrink()
        .min_w(54.0)
        .px(space::S)
        .gap(6.0)
        .radius(radius::M)
        .center_y()
        .role("button")
        .label(format!("Permission mode: {label}"))
        .help(label.clone())
        .child(mode_icon(theme, current, 14.0, disabled))
        .child(
            text(label)
                .font(theme.text(size::SMALL, 400.0))
                .color(fg)
                .truncate()
                .min_w(0.0),
        )
        .child(
            icons::view(
                &icons::CHEVRON_DOWN,
                12.0,
                if disabled { fg } else { base.alpha(0.7) },
            )
            .key("permission-mode-chevron"),
        );
    if disabled {
        chip.disabled(true)
    } else {
        focusable(chip, theme)
            .hover_fill(theme.raised)
            .on_press(on_press)
    }
}

fn current_picker_data(
    s: &State,
) -> Option<(Option<PermissionMode>, PermissionMode, &[PermissionMode])> {
    if s.new_session_target().is_some() {
        let model = s.draft_model();
        let modes = draft_permission_modes(model.as_deref(), s.new_sessions.permission_mode);
        return Some((
            s.new_sessions.permission_mode,
            DEFAULT_PERMISSION_MODE,
            modes,
        ));
    }
    if s.active_page != super::ActivePage::Chat {
        return None;
    }
    let id = s.chat_id()?;
    if s.session_private(&id)
        || s.bots
            .iter()
            .any(|bot| bot.session_id == id && bot.personal())
    {
        return None;
    }
    let info = s.session_permissions.get(&id)?;
    if info.permission_modes.is_empty() {
        return None;
    }
    Some((
        info.permission_mode,
        info.effective(),
        &info.permission_modes,
    ))
}

/// A flat, always-visible option row for a settings page (Bot Settings, the overview card).
/// `key` is supplied by the caller so the page and the popover never share element keys.
#[allow(clippy::too_many_arguments)]
pub(crate) fn inline_option(
    theme: &Theme,
    key: &str,
    mode: PermissionMode,
    title: String,
    description: &str,
    selected: bool,
    warn_title: bool,
    disabled: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let title_color = if warn_title { theme.warn } else { theme.fg };
    let mut item = row()
        .key(key.to_owned())
        .w_full()
        .min_w(0.0)
        .px(space::L)
        .py(space::S + 2.0)
        .gap(10.0)
        .role("radio")
        .a11y_selected(selected)
        .label(title.clone())
        .child(row().pt(2.0).child(mode_icon(theme, mode, 14.0, disabled)))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(title)
                        .font(theme.text(size::SMALL + 0.5, 500.0))
                        .color(if disabled {
                            title_color.alpha(0.5)
                        } else {
                            title_color
                        })
                        .wrap()
                        .min_w(0.0)
                        .max_w(420.0),
                )
                .child(
                    text(description.to_owned())
                        .font(theme.text(size::TINY, 400.0))
                        .color(if disabled {
                            theme.muted.alpha(0.5)
                        } else {
                            theme.muted
                        })
                        .wrap()
                        .w_full()
                        .min_w(0.0),
                ),
        );
    if selected {
        item = item.child(
            row()
                .pt(2.0)
                .child(icons::view(&icons::TICK, 14.0, theme.accent)),
        );
    }
    if selected && !disabled {
        item = item.fill(theme.raised);
    }
    if disabled {
        focusable(item, theme).disabled(true).opacity(0.6)
    } else {
        focusable(item, theme)
            .hover_fill(theme.raised)
            .on_press(on_press)
    }
}

struct OptionRow {
    mode: PermissionMode,
    title: String,
    description: &'static str,
    selected: bool,
    warn_title: bool,
}

fn option_row(theme: &Theme, idx: usize, option: OptionRow, active: bool) -> El {
    let OptionRow {
        mode,
        title,
        description,
        selected,
        warn_title,
    } = option;
    let title_color = if warn_title { theme.warn } else { theme.fg };
    let key = option_key(idx);
    let mut item = row()
        .key(key)
        .w_full()
        .min_w(0.0)
        .px(10.0)
        .py(space::S)
        .gap(10.0)
        .radius(radius::M)
        .role("option")
        .a11y_selected(selected)
        .label(title.clone())
        .child(row().pt(2.0).child(mode_icon(theme, mode, 14.0, false)))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(title)
                        .font(theme.text(size::SMALL, 500.0))
                        .color(title_color)
                        .truncate()
                        .min_w(0.0),
                )
                .child(
                    text(description)
                        .font(theme.text(size::TINY, 400.0))
                        .color(theme.muted)
                        .wrap()
                        .w_full()
                        .min_w(0.0),
                ),
        );
    if selected {
        item = item.child(
            row()
                .pt(2.0)
                .child(icons::view(&icons::TICK, 14.0, theme.accent)),
        );
    }
    if selected || active {
        item = item.fill(theme.raised);
    }
    let callback =
        move |s: &mut State, tx: &mut Tx| s.choose_permission_mode((idx != 0).then_some(mode), tx);
    focusable(item, theme)
        .hover_fill(theme.raised)
        .on_press(callback)
        .on_key(move |s: &mut State, event: &KeyEvent, tx| {
            if event.key != Key::Enter || event.mods != rune::Mods::default() {
                return false;
            }
            callback(s, tx);
            true
        })
}

/// Width of the popover on a wide window (`width={300}`).
const WIDTH: f32 = 300.0;

/// How many lines more than one a description takes. A popover needs its height before the text is
/// laid out, so this estimates, a little on the high side.
fn extra_lines(theme: &Theme, description: &str, selected: bool, width: f32) -> f32 {
    // The list's and the row's padding, the icon and its gap; the tick and its gap.
    let room = width - 56.0 - if selected { 24.0 } else { 0.0 };
    let words = description.chars().count() as f32 * 5.35 * theme.font_scale;
    (words / room.max(1.0)).ceil().max(1.0) - 1.0
}

/// The open permission mode popover, rendered last in the window root.
pub fn view(s: &State, theme: &Theme, window: (f32, f32), narrow: bool) -> Option<El> {
    if !s.permission_picker.open {
        return None;
    }
    let (value, effective, modes) = current_picker_data(s)?;
    let active = s.permission_picker.active.min(modes.len());
    let mut rows = Vec::with_capacity(modes.len() + 2);
    rows.push(option_row(
        theme,
        0,
        OptionRow {
            mode: effective,
            title: format!("Default ({})", effective.label()),
            description: "Inherit workspace/app default",
            selected: value.is_none(),
            warn_title: false,
        },
        active == 0,
    ));
    rows.push(
        el().key("permission-divider")
            .w_full()
            .h(1.0)
            .my(space::XS)
            .fill(theme.hairline),
    );
    for (i, &mode) in modes.iter().enumerate() {
        let idx = i + 1;
        rows.push(option_row(
            theme,
            idx,
            OptionRow {
                mode,
                title: mode.label().to_owned(),
                description: mode.description(),
                selected: value == Some(mode),
                warn_title: mode.is_full_access(),
            },
            active == idx,
        ));
    }

    let avail = (window.1
        - theme.insets.top
        - theme.insets.bottom_or_keyboard()
        - if narrow { 48.0 } else { 16.0 })
    .max(120.0);
    let width = if narrow {
        window.0 - theme.insets.left - theme.insets.right
    } else {
        WIDTH
    };
    let wrapped: f32 = modes
        .iter()
        .map(|&mode| extra_lines(theme, mode.description(), value == Some(mode), width))
        .sum();
    let wanted_h = (66.0 + (modes.len() as f32) * 56.0 + wrapped * 16.0) * theme.font_scale;
    let height = (wanted_h + if narrow { 16.0 } else { 0.0 })
        .min(320.0)
        .min(avail);

    let list = col()
        .key("permission-mode-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(6.0)
        .gap(2.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .role("listbox")
        .label("Permission mode")
        .key_layer(on_key_down)
        .children(rows);

    let contents = if narrow {
        col()
            .h_full()
            .min_h(0.0)
            .child(super::kit::sheet::grabber(theme, PERMISSION_POPOVER))
            .child(list)
    } else {
        list
    };

    Some(popover(
        theme,
        Popover {
            key: PERMISSION_POPOVER,
            anchor: PERMISSION_BTN,
            sheet: narrow,
            width: WIDTH,
            height,
            align: Align::Start,
        },
        State::close_permission_picker,
        contents,
    ))
}

fn on_key_down(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let mods = event.mods;
    if mods.cmd || mods.ctrl || mods.alt {
        return false;
    }
    let Some((_, _, modes)) = current_picker_data(s) else {
        return false;
    };
    let total = modes.len() + 1;
    let active = s.permission_picker.active.min(modes.len());
    match event.key {
        Key::Up => {
            let next = if active == 0 { total - 1 } else { active - 1 };
            s.permission_picker.active = next;
            tx.focus(option_key(next), tx.by_keys());
            true
        }
        Key::Down => {
            let next = (active + 1) % total;
            s.permission_picker.active = next;
            tx.focus(option_key(next), tx.by_keys());
            true
        }
        Key::Escape => {
            s.close_permission_picker(tx);
            true
        }
        _ => false,
    }
}

impl State {
    pub(super) fn permission_picker_disabled(&self, session_id: &str) -> bool {
        !self.permission_picker.connected(self.online, self.lost)
            || self.running(session_id)
            || self.handoff_locked(session_id)
            || self
                .session_permissions
                .get(session_id)
                .is_some_and(|info| info.compacting || info.migrating)
            || self
                .bots
                .iter()
                .any(|bot| bot.session_id == session_id && (bot.compacting || bot.summarizing))
            || self
                .overview
                .store
                .session(session_id)
                .is_some_and(|session| session.compacting || session.summarizing)
    }

    /// Whether a permission choice for `session_id` is refused right now (offline, busy,
    /// compacting, migrating, personal or private chat).
    pub(in crate::ui) fn session_permission_disabled(&self, session_id: &str) -> bool {
        self.permission_picker_disabled(session_id)
            || self.session_private(session_id)
            || self
                .bots
                .iter()
                .any(|bot| bot.session_id == session_id && bot.personal())
    }

    fn can_choose_permission(&self) -> bool {
        if let Some(target) = self.new_session_target() {
            return self.permission_picker.connected(self.online, self.lost)
                && !self.new_sessions.pending.contains_key(&target.key());
        }
        self.chat_id()
            .is_some_and(|id| !self.permission_picker_disabled(&id))
    }

    pub fn open_permission_picker(&mut self, tx: &mut Tx) {
        if self.permission_picker.open {
            self.close_permission_picker(tx);
            return;
        }
        let Some((value, _, modes)) = current_picker_data(self) else {
            return;
        };
        if !self.can_choose_permission() {
            return;
        }
        let active = value
            .and_then(|v| modes.iter().position(|m| *m == v).map(|i| i + 1))
            .unwrap_or(0);
        self.permission_picker.open = true;
        self.permission_picker.active = active;
        tx.focus(option_key(active), true);
    }

    pub fn close_permission_picker(&mut self, tx: &mut Tx) {
        if !self.permission_picker.open {
            return;
        }
        self.permission_picker.open = false;
        tx.focus(PERMISSION_BTN, tx.by_keys());
    }

    pub fn choose_permission_mode(&mut self, mode: Option<PermissionMode>, tx: &mut Tx) {
        self.close_permission_picker(tx);
        if !self.can_choose_permission() {
            return;
        }
        if !current_picker_data(self).is_some_and(|(value, _, modes)| {
            value != mode && mode.is_none_or(|mode| modes.contains(&mode))
        }) {
            return;
        }
        if self.new_session_target().is_some() {
            self.new_sessions.permission_mode = mode;
            return;
        }
        let Some(session_id) = self.chat_id() else {
            return;
        };
        self.apply_session_permission(&session_id, mode);
    }

    /// Picks a mode for `session_id` from outside the composer popover (Bot Settings, overview
    /// card). Rejects the same things the popover rejects; otherwise sends the same PATCH with
    /// the same optimistic update and rollback.
    pub(in crate::ui) fn select_session_permission(
        &mut self,
        session_id: &str,
        mode: Option<PermissionMode>,
    ) -> bool {
        self.permission_picker.open = false;
        if self.session_permission_disabled(session_id) {
            return false;
        }
        let Some(info) = self.session_permissions.get(session_id) else {
            return false;
        };
        if info.permission_modes.is_empty()
            || (info.permission_mode == mode)
            || mode.is_some_and(|mode| !info.permission_modes.contains(&mode))
        {
            return false;
        }
        self.apply_session_permission(session_id, mode);
        true
    }

    fn apply_session_permission(&mut self, session_id: &str, mode: Option<PermissionMode>) {
        let Some(info) = self.session_permissions.get_mut(session_id) else {
            return;
        };
        if self.permission_picker.preview {
            info.permission_mode = mode;
            return;
        }
        self.permission_seq = self.permission_seq.wrapping_add(1);
        let seq = self.permission_seq;
        let pending = self
            .permission_pending
            .entry(session_id.to_owned())
            .or_insert_with(|| PendingPermission {
                seq,
                confirmed: info.clone(),
            });
        pending.seq = seq;
        info.permission_mode = mode;
        self.ask(Request::SetSessionPermission {
            session_id: session_id.to_owned(),
            permission_mode: mode,
            seq,
        });
    }

    /// The session of the bot whose settings are open, if any.
    fn preferences_bot_session_id(&self) -> Option<&str> {
        let ses = self.preferences.session.as_ref()?;
        self.bots
            .iter()
            .find(|b| b.id == ses.bot_id)
            .map(|b| b.session_id.as_str())
    }

    pub(in crate::ui) fn refresh_open_session_permission(&mut self, session_id: &str) {
        if self.focused_session_id() == Some(session_id)
            || self.session_permissions.contains_key(session_id)
        {
            self.fetch_session_permission(session_id);
        }
    }

    pub(in crate::ui) fn fetch_session_permission(&mut self, session_id: &str) {
        if self.session_private(session_id)
            || self
                .bots
                .iter()
                .any(|bot| bot.session_id == session_id && bot.personal())
        {
            return;
        }
        self.ask(Request::SessionPermission {
            session_id: session_id.to_owned(),
        });
    }

    pub(in crate::ui) fn on_session_permission(
        &mut self,
        session_id: String,
        result: Result<SessionPermissionInfo, String>,
    ) {
        if !self.permission_pending.contains_key(&session_id)
            && let Ok(info) = result
        {
            self.session_permissions.insert(session_id, info);
        }
    }

    pub(in crate::ui) fn on_session_permission_set(
        &mut self,
        session_id: String,
        mode: Option<PermissionMode>,
        seq: u64,
        result: Result<(), String>,
    ) {
        let Some(pending) = self.permission_pending.get_mut(&session_id) else {
            return;
        };
        // The loader applies patches in order. Earlier successes advance the
        // rollback value without changing the visible, newer selection.
        if result.is_ok() {
            pending.confirmed.permission_mode = mode;
        }
        if pending.seq != seq {
            return;
        }
        // PATCH lacks the derived fields. Refresh the effective mode and
        // supported options after saving or after an ambiguous failure.
        let pending = self.permission_pending.remove(&session_id).unwrap();
        self.session_permissions
            .insert(session_id.clone(), pending.confirmed);
        self.fetch_session_permission(&session_id);
        let watching = if self.preferences.session.is_some() {
            self.preferences_bot_session_id() == Some(session_id.as_str())
        } else {
            self.active_page == super::ActivePage::Chat
                && self.focused_session_id() == Some(session_id.as_str())
        };
        if let Err(err) = result
            && watching
        {
            self.show_toast(
                format!("Could not update permission mode: {err}"),
                ToastTone::Error,
            );
        }
    }
}
