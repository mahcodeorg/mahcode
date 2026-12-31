//! The draft's page: the web app's title and words, the message box and the model picker.

use std::rc::Rc;

use rune::{Align, El, ScrollSpec, Tx, col, row, text};

use super::super::kit::{self, Theme, Tone, space};
use super::super::{
    State, chat, composer, composer_attach, composer_attachments, frame, permission_picker,
};
use crate::model::create::Target;
use crate::model::model_label;
use crate::model::permissions::DEFAULT_PERMISSION_MODE;

/// Workspace name, else project name (`draftLabel`).
pub(super) fn label(s: &State, target: &Target) -> Option<String> {
    let store = &s.sidebar.store;
    store
        .workspaces
        .values()
        .flatten()
        .find(|w| Some(&w.id) == target.workspace_id.as_ref())
        .map(|w| w.title().to_owned())
        .or_else(|| {
            store
                .projects
                .iter()
                .find(|p| Some(&p.id) == target.project_id.as_ref())
                .map(|p| p.name.clone())
        })
}

fn words(theme: &Theme, what: String, size: f32, weight: f32, color: rune::Color) -> El {
    text(what)
        .font(theme.text(size, weight))
        .color(color)
        .wrap()
        .w_full()
        .max_w(440.0)
        .align(Align::Center)
}

fn message_box(s: &State, key: &str, theme: &Theme) -> El {
    let offline = s.lost;
    let creating = s.new_sessions.pending.contains_key(key);
    let value = s.draft_text();
    let field = kit::field(
        theme,
        kit::Field {
            key: "new-session-text",
            value,
            placeholder: if offline {
                "Waiting for connection…"
            } else {
                "Ask Mahcode"
            },
            edit: State::draft_edit,
            submit: |s: &mut State, _| s.send_draft(),
            changed: |s: &mut State, _| {
                super::super::composer_menu::history::reset_nav(s);
                s.save();
            },
        },
    )
    .return_inserts_newline(!s.app_prefs.send_on_enter)
    .on_input_key(super::super::composer_menu::history::on_draft_history_key)
    .on_input_paste(|s: &mut State, content, tx| s.paste_attachments(content, tx));
    let body = match composer_attachments::strip_view(s, key, theme) {
        Some(strip) => col().w_full().child(strip).child(field),
        None => field,
    };
    let model = s.draft_model();
    let (name, effort) = model_label::label(model.as_deref(), &s.models);
    let choose = (!s.choices.is_empty() && !offline && !creating).then_some(State::open_picker);
    let leading = vec![
        composer_attach::button(s, theme, s.can_attach()),
        kit::model_label(theme, model.as_deref(), &name, effort, choose).shrink(),
        permission_picker::button(
            theme,
            s.new_sessions.permission_mode,
            DEFAULT_PERMISSION_MODE,
            !s.permission_picker.connected(s.online, s.lost) || creating,
            State::open_permission_picker,
        ),
    ];
    let empty = value.text.trim().is_empty() && s.attachments_of(key).is_empty();
    let ready = !empty && !offline && !creating && !s.has_preparing_attachments(key);
    let mut panel = kit::panel(
        theme,
        s.new_sessions.focused,
        |s: &mut State, focused, _| s.new_sessions.focused = focused,
        body,
        leading,
        kit::send_button(theme, ready, |s: &mut State, _: &mut Tx| s.send_draft()),
    )
    .key(composer::BOX);
    if s.composer_dragging && s.can_attach() {
        panel = panel.child(composer_attachments::drop_overlay(theme));
    }
    panel
}

pub fn view(s: &State, theme: &Rc<Theme>, narrow: bool) -> El {
    let Some(target) = s.new_session_target() else {
        return col();
    };
    let key = target.key();
    let title = label(s, target).map_or_else(
        || "New session".to_owned(),
        |name| format!("New session in {name}"),
    );
    let hero = col()
        .w_full()
        .min_h_frac(1.0)
        .center()
        .gap(6.0)
        .padding(space::XL)
        .child(words(theme, title, 18.0, 500.0, theme.fg).key("new-session-title"))
        .child(words(
            theme,
            "It is created when you send the first message.".to_owned(),
            14.0,
            400.0,
            theme.muted,
        ));
    let mut below = chat::column(narrow).gap(space::S);
    if let Some(why) = s.new_sessions.failed.get(&key) {
        // A notice, not a pill: the daemon's reason wraps instead of being cut.
        below = below.child(kit::notice(
            theme,
            "new-session-failed",
            Tone::Danger,
            why.clone(),
        ));
    }
    if s.lost {
        below = below.child(row().w_full().justify_center().child(kit::banner(
            theme,
            "offline",
            Tone::Warn,
            "Offline, reconnecting. What you see may be behind.",
        )));
    }
    below = below.child(row().w_full().child(message_box(s, &key, theme)));
    let bottom_pad = if theme.insets.keyboard > 0.0 {
        theme.insets.keyboard + space::M
    } else if narrow {
        theme.insets.bottom.max(space::M)
    } else {
        space::M
    };
    chat::drop_target(col().key("new-session").w_full().h_full().min_h(0.0))
        .children(
            narrow.then(|| chat::swipe_zone(true, frame::chat_bar::empty(theme, "New session"))),
        )
        .child(
            chat::swipe_zone(
                narrow,
                col()
                    .key("new-session-hero")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    }),
            )
            .child(hero),
        )
        .child(col().w_full().items_center().pb(bottom_pad).child(below))
}
