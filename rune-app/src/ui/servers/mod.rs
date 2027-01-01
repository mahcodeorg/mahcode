//! Server switcher bar, dropdown menu, dialogs, and auth notice.

pub mod bar;
pub mod form;
pub mod manage;
pub mod pair;
pub mod welcome;

use std::fmt;

use rune::{El, Key, KeyEvent, TextEdit, Tx};

use super::kit::{self, Theme, ToastTone, icons, size, space};
use super::{State, TOKEN_NOT_REMEMBERED, TokenEdit};
use crate::model::auth::{
    AuthState, RELAY_REVOKED_MESSAGE, TOKEN_REJECTED_MESSAGE, now_ms, throttled_message,
};
use crate::model::server_rows::server_rows;
use crate::model::servers::{Server, ServerDraft, Token};

/// Editable state of the Add/Edit server dialog. `Debug` never prints the token text.
pub struct ServerFormState {
    pub editing_id: Option<String>,
    pub is_relay: bool,
    pub had_saved_token: bool,
    pub token_removed: bool,
    pub from_manage: bool,
    pub notice: Option<String>,
    pub error: Option<String>,
    pub name: TextEdit,
    pub base_url: TextEdit,
    pub token: TextEdit,
    pub remember_token: bool,
}

impl fmt::Debug for ServerFormState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerFormState")
            .field("editing_id", &self.editing_id)
            .field("is_relay", &self.is_relay)
            .field("had_saved_token", &self.had_saved_token)
            .field("token_removed", &self.token_removed)
            .field("from_manage", &self.from_manage)
            .field("notice", &self.notice)
            .field("error", &self.error)
            .field("name", &self.name.text)
            .field("base_url", &self.base_url.text)
            .field("token", &"<redacted>")
            .field("remember_token", &self.remember_token)
            .finish()
    }
}

impl ServerFormState {
    pub fn for_add(from_manage: bool) -> Self {
        Self {
            editing_id: None,
            is_relay: false,
            had_saved_token: false,
            token_removed: false,
            from_manage,
            notice: None,
            error: None,
            name: TextEdit::default(),
            base_url: TextEdit::default(),
            token: TextEdit::default().secure(),
            remember_token: true,
        }
    }

    pub fn for_edit(server: &Server, notice: Option<String>, from_manage: bool) -> Self {
        Self {
            editing_id: Some(server.id.clone()),
            is_relay: server.is_relay(),
            had_saved_token: server.has_token,
            token_removed: false,
            from_manage,
            notice,
            error: None,
            name: TextEdit::new(server.name.clone()),
            base_url: TextEdit::new(server.base_url.clone()),
            token: TextEdit::default().secure(),
            remember_token: server.remember_token,
        }
    }

    /// Computes how the current form state modifies the server's bearer token.
    pub fn token_edit(&self) -> TokenEdit {
        if self.token_removed {
            TokenEdit::Clear
        } else if !self.token.text.trim().is_empty() {
            TokenEdit::Set(Token::new(self.token.text.trim().to_owned()))
        } else {
            TokenEdit::Keep
        }
    }

    pub fn to_draft(&self) -> ServerDraft {
        let token = if self.token_removed {
            None
        } else {
            let trimmed = self.token.text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        };
        ServerDraft {
            name: self.name.text.clone(),
            base_url: self.base_url.text.clone(),
            token,
            remember_token: self.remember_token,
        }
    }
}

/// UI state for the server switcher, dialogs, and forms. Kept across `reset_for_server`.
#[derive(Default)]
pub struct ServersUi {
    pub menu_open: bool,
    pub manage_open: bool,
    pub form: Option<ServerFormState>,
    pub confirm_remove: Option<(String, String)>,
    pub connecting_dialog_id: Option<String>,
}

fn digit_shortcut(ev: &KeyEvent) -> Option<usize> {
    if ev.mods.shift || ev.mods.alt {
        return None;
    }
    let ch = match &ev.key {
        Key::Command(c) if ('1'..='9').contains(c) => *c,
        Key::Text(t) if ev.mods.cmd && t.len() == 1 => {
            let c = t.chars().next()?;
            if ('1'..='9').contains(&c) {
                c
            } else {
                return None;
            }
        }
        _ => return None,
    };
    Some((ch as u8 - b'1') as usize)
}

impl State {
    pub fn has_open_dialog(&self) -> bool {
        self.servers_ui.form.is_some()
            || self.combine.dialog.is_some()
            || self.handoff.dialog.is_some()
            || self.servers_ui.manage_open
            || self.servers_ui.confirm_remove.is_some()
            || self.pairing.is_some()
            || self.confirm_switch.is_some()
            || self.app_settings.open
            || self.preferences.session.is_some()
            || self.sidebar.bot_dialog.is_some()
            || self.overview.list_open
            || self.overview.deleting.is_some()
            || self.overview.compaction_live.is_some()
            || self.overview.context_session.is_some()
            || self.viewer.is_some()
    }

    pub fn toggle_server_menu(&mut self) {
        self.servers_ui.menu_open = !self.servers_ui.menu_open;
        if self.servers_ui.menu_open {
            self.load_probe_tokens();
        }
    }

    pub fn close_server_menu(&mut self, tx: &mut Tx, restore_focus: bool) {
        if !self.servers_ui.menu_open {
            return;
        }
        self.servers_ui.menu_open = false;
        if restore_focus {
            tx.return_focus(bar::BAR_KEY.to_owned(), tx.by_keys());
        }
    }

    pub fn open_add_server_form(&mut self, from_manage: bool) {
        self.servers_ui.menu_open = false;
        if from_manage {
            self.servers_ui.manage_open = false;
        }
        self.servers_ui.form = Some(ServerFormState::for_add(from_manage));
    }

    pub fn open_edit_server_form(&mut self, id: &str, notice: Option<String>, from_manage: bool) {
        let Some(server) = self.servers.servers.iter().find(|s| s.id == id).cloned() else {
            return;
        };
        self.servers_ui.menu_open = false;
        if from_manage {
            self.servers_ui.manage_open = false;
        }
        self.servers_ui.form = Some(ServerFormState::for_edit(&server, notice, from_manage));
    }

    pub fn close_server_form(&mut self) {
        let from_manage = self
            .servers_ui
            .form
            .take()
            .is_some_and(|form| form.from_manage);
        if from_manage {
            self.servers_ui.manage_open = true;
        }
    }

    pub fn open_manage_servers(&mut self) {
        self.servers_ui.menu_open = false;
        self.servers_ui.manage_open = true;
        self.load_probe_tokens();
    }

    pub fn close_manage_servers(&mut self) {
        self.servers_ui.manage_open = false;
        self.servers_ui.connecting_dialog_id = None;
    }

    pub fn handle_server_shortcut(&mut self, ev: &KeyEvent) -> bool {
        if self.has_open_dialog() {
            return false;
        }
        let Some(idx) = digit_shortcut(ev) else {
            return false;
        };
        let rows = server_rows(self);
        let Some(row) = rows.get(idx) else {
            return false;
        };
        self.servers_ui.menu_open = false;
        if !row.id.is_empty() && !row.active {
            self.connect_to(&row.id);
            self.sync_server_error();
        }
        true
    }

    /// Surfaces pending `server_error` values as toasts or opens the edit form for a missing token.
    pub fn sync_server_error(&mut self) -> bool {
        let mut dirty = false;
        if let Some(target_id) = self.servers_ui.connecting_dialog_id.clone()
            && self.active_server_id.as_deref() == Some(target_id.as_str())
        {
            self.servers_ui.connecting_dialog_id = None;
            self.servers_ui.manage_open = false;
            dirty = true;
        }
        if self.servers_ui.form.is_some() {
            return dirty;
        }
        // The list shows its errors below the server; only a missing token opens the form there.
        let from_manage = self.servers_ui.manage_open;
        let asks_token = |(id, msg): &(String, String)| {
            msg == TOKEN_NOT_REMEMBERED && self.servers.servers.iter().any(|s| &s.id == id)
        };
        if from_manage && !self.server_error.as_ref().is_some_and(asks_token) {
            return dirty;
        }
        let Some((id, msg)) = self.server_error.take() else {
            return dirty;
        };
        if msg == TOKEN_NOT_REMEMBERED
            && !id.is_empty()
            && self.servers.servers.iter().any(|s| s.id == id)
        {
            self.open_edit_server_form(&id, Some(msg), from_manage);
        } else {
            self.show_toast(msg, ToastTone::Error);
        }
        true
    }
}

pub fn confirm_switch_dialog(s: &State, theme: &Theme) -> Option<El> {
    let (_, count) = s.confirm_switch.as_ref()?;
    let message = if *count == 1 {
        "1 attachment that hasn't been sent will be removed.".to_owned()
    } else {
        format!("{count} attachments that haven't been sent will be removed.")
    };
    Some(kit::confirm(
        theme,
        kit::Confirm {
            key: "confirm-switch-dialog",
            title: "Switch server?",
            message,
            confirm: "Switch",
            busy: false,
            error: None,
        },
        |st: &mut State| st.confirm_switch = None,
        |st: &mut State| st.confirm_pending_switch(),
    ))
}

/// Strip shown above the chat and offline screens when a server rejects the token or throttles.
pub fn auth_notice(s: &State, theme: &Theme) -> Option<El> {
    let is_relay = s
        .active_server_id
        .as_deref()
        .and_then(|id| s.servers.servers.iter().find(|srv| srv.id == id))
        .is_some_and(crate::model::servers::Server::is_relay);
    let (fill, border, icon, icon_color, message, show_update) = match s.auth {
        AuthState::Ok => return None,
        AuthState::TokenRejected => (
            theme.danger.alpha(0.05),
            theme.danger.alpha(0.30),
            &icons::LOCK,
            theme.danger,
            if is_relay {
                RELAY_REVOKED_MESSAGE.to_owned()
            } else {
                TOKEN_REJECTED_MESSAGE.to_owned()
            },
            s.active_server_id.is_some() && !is_relay,
        ),
        AuthState::Throttled { until_ms } => (
            theme.warn.alpha(0.10),
            theme.warn.alpha(0.30),
            &icons::ALERT,
            theme.warn,
            throttled_message(until_ms, now_ms()),
            false,
        ),
    };
    let mut strip = rune::row()
        .key("auth-notice")
        .w_full()
        .px(space::M)
        .py(6.0)
        .gap(space::S)
        .center_y()
        .justify_center()
        .flex_wrap()
        .fill(fill)
        .border_sides([0.0, 0.0, 1.0, 0.0], border)
        .role("alert")
        .child(icons::view(icon, 14.0, icon_color))
        .child(
            rune::text(message)
                .font(theme.text(size::SMALL, 450.0))
                .color(theme.fg),
        );
    if show_update && let Some(id) = s.active_server_id.clone() {
        strip = strip.child(kit::link_button(
            theme,
            "auth-update-token",
            "Update token",
            move |st: &mut State| st.open_edit_server_form(&id, None, false),
        ));
    } else if is_relay && s.auth == AuthState::TokenRejected {
        strip = strip.child(kit::link_button(
            theme,
            "auth-pair-again",
            "Pair again",
            |st: &mut State| st.open_pairing_from(None, false),
        ));
    }
    Some(strip)
}

/// Overlays rendered at the window root (menu, confirm switch, and dialogs).
pub fn overlays(
    s: &State,
    theme: &Theme,
    _width: f32,
    _height: f32,
    narrow: bool,
    reduced_motion: bool,
) -> Vec<El> {
    let mut out = Vec::new();
    if let Some(manage) = manage::dialog(s, theme, narrow, reduced_motion) {
        out.push(manage);
    }
    if let Some(form) = form::dialog(s, theme, narrow) {
        out.push(form);
    }
    if let Some(remove) = manage::confirm_remove_dialog(s, theme) {
        out.push(remove);
    }
    if let Some(pair) = pair::dialog(s, theme, narrow, reduced_motion) {
        out.push(pair);
    }
    if let Some(menu) = bar::menu_overlay(s, theme, reduced_motion) {
        out.push(menu);
    }
    if let Some(confirm) = confirm_switch_dialog(s, theme) {
        out.push(confirm);
    }
    out
}
