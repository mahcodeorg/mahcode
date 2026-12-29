//! Add/Edit server dialog matching `frontend/src/components/servers/ServerForm.tsx`.

use rune::{
    Color, El, Key, KeyEvent, ScrollSpec, Shadow, TextEdit, Tx, col, row, text, text_input,
};

use super::super::State;
use super::super::kit::{self, Dialog, Look, Theme, Tone, focusable, icons, radius, size, space};
use super::super::{AddServerOutcome, UpdateServerOutcome};
use crate::model::servers::{self, TOKEN_TRANSPORT_MESSAGE};

pub const FORM_KEY: &str = "server-form-dialog";
pub const NAME_KEY: &str = "server-form-name";
pub const URL_KEY: &str = "server-form-url";
pub const TOKEN_KEY: &str = "server-form-token";
pub const REMEMBER_KEY: &str = "server-form-remember";
pub const REMOVE_TOKEN_KEY: &str = "server-form-remove-token";
pub const SAVE_KEY: &str = "server-form-save";
pub const CANCEL_KEY: &str = "server-form-cancel";

const TOKEN_CLEARED_NOTICE: &str =
    "The address changed, so the saved token was removed. Enter the token for the new address.";

fn glow(color: Color) -> Shadow {
    Shadow {
        x: 0.0,
        y: 0.0,
        blur: 4.0,
        spread: 2.5,
        color,
        inset: false,
    }
}

pub(super) fn field_box(theme: &Theme, focused: bool, input: El) -> El {
    let mut box_el = row()
        .w_full()
        .h(38.0)
        .px(space::M)
        .center_y()
        .radius(radius::L)
        .fill(theme.fg.alpha(if focused { 0.06 } else { 0.04 }))
        .border(
            1.0,
            if focused {
                theme.accent.alpha(0.65)
            } else {
                theme.border
            },
        )
        .child(input);
    if focused {
        box_el = box_el.box_shadow(glow(theme.accent.alpha(0.16)));
    }
    box_el
}

pub(super) fn labelled_field(
    theme: &Theme,
    label: &str,
    control: El,
    hint: Option<&str>,
    action: Option<El>,
) -> El {
    let mut head = row().w_full().center_y().gap(space::S).child(
        text(label.to_owned())
            .font(theme.text(size::UI, 500.0))
            .color(theme.fg)
            .grow(1.0)
            .min_w(0.0),
    );
    if let Some(action) = action {
        head = head.child(action);
    }
    let mut out = col()
        .w_full()
        .gap(space::XS + 2.0)
        .child(head)
        .child(control);
    if let Some(hint) = hint {
        out = out.child(
            text(hint.to_owned())
                .font(theme.text(size::SMALL - 0.5, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full(),
        );
    }
    out
}

fn submit_on_enter(ev: &KeyEvent, st: &mut State, tx: &mut Tx) -> bool {
    if matches!(ev.key, Key::Enter) {
        st.submit_server_form(tx);
        true
    } else {
        false
    }
}

impl State {
    pub fn submit_server_form(&mut self, tx: &mut Tx) {
        let Some(form) = self.servers_ui.form.as_ref() else {
            return;
        };
        let editing_id = form.editing_id.clone();
        let draft = form.to_draft();
        let token_edit = form.token_edit();

        if let Some(id) = editing_id {
            match self.update_server(&id, draft, token_edit) {
                UpdateServerOutcome::Updated {
                    token_cleared: true,
                } => {
                    if let Some(form) = self.servers_ui.form.as_mut() {
                        form.had_saved_token = false;
                        form.token_removed = false;
                        form.token = TextEdit::default().secure();
                        form.notice = Some(TOKEN_CLEARED_NOTICE.to_owned());
                        form.error = None;
                    }
                    tx.focus(TOKEN_KEY.to_owned(), true);
                }
                UpdateServerOutcome::Updated {
                    token_cleared: false,
                } => {
                    self.close_server_form();
                }
                UpdateServerOutcome::Invalid(msg) => {
                    self.server_error = None;
                    if let Some(form) = self.servers_ui.form.as_mut() {
                        form.error = Some(msg.to_owned());
                    }
                }
                UpdateServerOutcome::Error(msg) => {
                    self.server_error = None;
                    if let Some(form) = self.servers_ui.form.as_mut() {
                        form.error = Some(msg);
                    }
                }
                UpdateServerOutcome::NotFound => {
                    self.close_server_form();
                }
            }
        } else {
            match self.add_server(draft) {
                AddServerOutcome::Added { .. } => {
                    self.close_server_form();
                }
                AddServerOutcome::Invalid(msg) => {
                    // The form shows it; it must not come back as a toast.
                    self.server_error = None;
                    if let Some(form) = self.servers_ui.form.as_mut() {
                        form.error = Some(msg.to_owned());
                    }
                }
                AddServerOutcome::Error(msg) => {
                    self.server_error = None;
                    if let Some(form) = self.servers_ui.form.as_mut() {
                        form.error = Some(msg);
                    }
                }
            }
        }
    }
}

/// Renders the Add/Edit server dialog when open.
pub fn dialog(s: &State, theme: &Theme, narrow: bool) -> Option<El> {
    let form = s.servers_ui.form.as_ref()?;
    let is_edit = form.editing_id.is_some();
    let title = if is_edit { "Edit server" } else { "Add server" };
    let focus_token_first = !form.is_relay && form.notice.is_some();

    let mut body_inner = col()
        .w_full()
        .px(space::L)
        .pt(if narrow { space::M } else { 0.0 })
        .pb(space::L)
        .gap(space::M);

    if let Some(notice) = &form.notice {
        body_inner = body_inner.child(kit::notice(
            theme,
            "server-form-notice",
            Tone::Neutral,
            notice.clone(),
        ));
    }

    let mut name_input = text_input(&form.name, theme.text(size::UI, 400.0))
        .key(NAME_KEY)
        .placeholder("\u{2009}Workstation", theme.faint)
        .color(theme.fg)
        .caret_color(theme.accent)
        .label("Name")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .on_edit(|st: &mut State| &mut st.servers_ui.form.as_mut().expect("form open").name)
        .on_input_change(|st: &mut State, _| {
            if let Some(f) = st.servers_ui.form.as_mut() {
                f.error = None;
            }
        })
        .on_key(|st: &mut State, ev, tx| submit_on_enter(ev, st, tx));
    if !focus_token_first {
        name_input = name_input.autofocus();
    }
    body_inner = body_inner.child(labelled_field(
        theme,
        "Name",
        field_box(theme, form.name.focused, name_input),
        None,
        None,
    ));

    if !form.is_relay {
        let url_input = text_input(&form.base_url, theme.mono(size::UI))
            .key(URL_KEY)
            .placeholder("http://127.0.0.1:4040", theme.faint)
            .color(theme.fg)
            .caret_color(theme.accent)
            .label("Base URL")
            .single_line()
            .grow(1.0)
            .min_w(0.0)
            .on_edit(|st: &mut State| &mut st.servers_ui.form.as_mut().expect("form open").base_url)
            .on_input_change(|st: &mut State, _| {
                if let Some(f) = st.servers_ui.form.as_mut() {
                    f.error = None;
                }
            })
            .on_key(|st: &mut State, ev, tx| submit_on_enter(ev, st, tx));
        body_inner = body_inner.child(labelled_field(
            theme,
            "Base URL",
            field_box(theme, form.base_url.focused, url_input),
            Some("Address of the mahcode daemon, e.g. http://192.168.1.10:4040"),
            None,
        ));

        let token_placeholder = if form.had_saved_token && !form.token_removed {
            "\u{2009}Saved. Leave empty to keep it."
        } else {
            "\u{2009}none"
        };
        let mut token_input = text_input(&form.token, theme.text(size::UI, 400.0))
            .key(TOKEN_KEY)
            .secure()
            .placeholder(token_placeholder, theme.faint)
            .color(theme.fg)
            .caret_color(theme.accent)
            .label("Bearer token")
            .single_line()
            .grow(1.0)
            .min_w(0.0)
            .on_edit(|st: &mut State| &mut st.servers_ui.form.as_mut().expect("form open").token)
            .on_input_change(|st: &mut State, _| {
                if let Some(f) = st.servers_ui.form.as_mut() {
                    if !f.token.text.is_empty() {
                        f.token_removed = false;
                    }
                    f.error = None;
                }
            })
            .on_key(|st: &mut State, ev, tx| submit_on_enter(ev, st, tx));
        if focus_token_first {
            token_input = token_input.autofocus();
        }
        let remove_btn = (form.had_saved_token && !form.token_removed).then(|| {
            kit::link_button(theme, REMOVE_TOKEN_KEY, "Remove token", |st: &mut State| {
                if let Some(f) = st.servers_ui.form.as_mut() {
                    f.token_removed = true;
                    f.token = TextEdit::default().secure();
                    f.error = None;
                }
            })
        });
        body_inner = body_inner.child(labelled_field(
            theme,
            "Bearer token",
            field_box(theme, form.token.focused, token_input),
            Some("Optional. Required when the daemon sets MAHCODE_API_TOKEN."),
            remove_btn,
        ));

        let has_token_value =
            !form.token.text.trim().is_empty() || (form.had_saved_token && !form.token_removed);
        let url_trimmed = form.base_url.text.trim();
        let insecure = has_token_value
            && !url_trimmed.is_empty()
            && !servers::can_send_token(&servers::normalize_base_url(url_trimmed));
        if insecure {
            body_inner = body_inner.child(
                text(format!("{TOKEN_TRANSPORT_MESSAGE} Use an https:// URL."))
                    .key("server-form-transport-warning")
                    .font(theme.text(size::SMALL, 450.0))
                    .color(theme.danger)
                    .wrap()
                    .w_full(),
            );
        }

        let checked = form.remember_token;
        let check_box = row()
            .size(16.0, 16.0)
            .shrink_by(0.0)
            .mt(2.0)
            .radius(4.0)
            .center()
            .fill(if checked {
                theme.accent
            } else {
                theme.fg.alpha(0.05)
            })
            .border(1.0, if checked { theme.accent } else { theme.border })
            .children(checked.then(|| icons::view(&icons::TICK, 11.0, theme.accent_fg)));
        let check_words = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(space::HAIR)
            .child(
                text("Remember token on this device")
                    .font(theme.text(size::CARD, 500.0))
                    .color(theme.fg)
                    .wrap()
                    .w_full(),
            )
            .child(
                text(if checked {
                    "Stored in the system keychain."
                } else {
                    "Kept until the app closes."
                })
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full(),
            );
        let remember_row = focusable(row(), theme)
            .key(REMEMBER_KEY)
            .w_full()
            .py(space::XS)
            .gap(space::M)
            .items_start()
            .radius(radius::S)
            .role("checkbox")
            .checked(checked)
            .label(format!(
                "Remember token on this device: {}",
                if checked { "On" } else { "Off" }
            ))
            .on_press(|st: &mut State| {
                if let Some(f) = st.servers_ui.form.as_mut() {
                    f.remember_token = !f.remember_token;
                }
            })
            .on_key(|st: &mut State, ev, _| {
                if matches!(ev.key, Key::Enter) || matches!(&ev.key, Key::Text(c) if c == " ") {
                    if let Some(f) = st.servers_ui.form.as_mut() {
                        f.remember_token = !f.remember_token;
                    }
                    true
                } else {
                    false
                }
            })
            .child(check_box)
            .child(check_words);
        body_inner = body_inner.child(remember_row);
    }

    if let Some(err) = &form.error {
        body_inner = body_inner.child(
            text(err.clone())
                .key("server-form-error")
                .font(theme.text(size::SMALL, 450.0))
                .color(theme.danger)
                .wrap()
                .w_full(),
        );
    }

    let body = col()
        .w_full()
        .min_h(0.0)
        .shrink_by(1.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(body_inner);

    let footer = row()
        .w_full()
        .px(space::L)
        .py(space::M)
        .gap(space::S)
        .justify_end()
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
        .child(kit::small_button(
            theme,
            CANCEL_KEY,
            None,
            "Cancel",
            Look::Quiet,
            |st: &mut State| st.close_server_form(),
        ))
        .child(kit::small_button(
            theme,
            SAVE_KEY,
            None,
            "Save",
            Look::Accent,
            |st: &mut State, tx: &mut Tx| st.submit_server_form(tx),
        ));

    Some(kit::sheet_dialog_tx(
        theme,
        Dialog {
            key: FORM_KEY,
            title,
            subtitle: None,
            width: 460.0,
            body,
            footer: Some(footer),
        },
        narrow,
        |st: &mut State, _| st.close_server_form(),
    ))
}
