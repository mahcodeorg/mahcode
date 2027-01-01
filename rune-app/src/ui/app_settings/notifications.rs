//! Notifications of one server on this device, matching `NotificationsSection.tsx`.

use rune::{El, col};

use crate::model::push::{PUSH_KINDS, PushKind, PushPermission, unavailable_reason};
use crate::ui::State;
use crate::ui::kit::{self, Theme, Tone, space};

fn kind_words(kind: PushKind) -> (&'static str, &'static str, &'static str) {
    match kind {
        PushKind::TurnFinished => (
            "finished",
            "Finished",
            "A session finished or stopped with an error.",
        ),
        PushKind::NeedsInput => (
            "questions",
            "Questions",
            "A session has a question for you.",
        ),
        PushKind::Permission => (
            "permission",
            "Permission requests",
            "A session asks for permission.",
        ),
    }
}

fn switch_row(
    theme: &Theme,
    key: &str,
    title: &str,
    hint: &str,
    checked: bool,
    disabled: bool,
    on_toggle: impl Fn(&mut State) + Clone + 'static,
) -> El {
    let toggle = kit::switch(theme, key, title, checked, disabled, on_toggle);
    kit::setting_row(theme, title, Some(hint), Some(toggle))
}

pub fn view(s: &State, theme: &Theme, phone: bool) -> El {
    let Some(push) = &s.push else {
        return kit::notice(
            theme,
            "app-settings-push-none",
            Tone::Neutral,
            "Notifications are available in the phone and Mac apps.",
        );
    };
    let id = s.active_server_id.clone().unwrap_or_default();
    let server = s
        .servers
        .servers
        .iter()
        .find(|server| server.id == id)
        .map_or_else(|| s.source_name.clone(), |server| server.name.clone());
    let prefs = push.view.prefs.get(&id).cloned().unwrap_or_default();
    let device = if push.is_mac() { "Mac" } else { "phone" };
    let stores = if push.is_mac() {
        "Apple"
    } else {
        "Apple or Google"
    };
    let reason = unavailable_reason(&push.view, &id);
    let loading = push.view.info.is_none() || !push.view.answers.contains_key(&id);
    // Turning off always works; turning on needs everything in place.
    let locked = push.busy || (!prefs.enabled && (loading || reason.is_some()));

    let mut page = col().w_full().gap(space::XL).child(kit::section_header_opt(
        theme,
        "Notifications",
        Some(&format!(
            "Alerts on this {device} when a session on {server} finishes or needs you."
        )),
        !phone,
    ));
    let notice = |key: &str, tone, text: String| kit::notice(theme, key, tone, text);
    if let Some(reason) = reason {
        page = page.child(notice(
            "app-settings-push-reason",
            Tone::Neutral,
            reason.to_owned(),
        ));
    } else {
        // Not allowed although the switch is on: taken back in the system.
        if prefs.enabled && push.view.permission == PushPermission::Prompt && !loading {
            page = page.child(notice(
                "app-settings-push-hint",
                Tone::Neutral,
                "Notifications are not allowed right now. Turn the switch off and on to be asked again.".to_owned(),
            ));
        }
        let error = push.view.errors.get(&id).or(push.view.token_error.as_ref());
        if prefs.enabled
            && let Some(error) = error
        {
            page = page.child(notice(
                "app-settings-push-error",
                Tone::Danger,
                format!("Not registered yet: {error}"),
            ));
        }
    }
    if let Some((of, text, failed)) = &push.view.notice
        && *of == id
    {
        let tone = if *failed { Tone::Danger } else { Tone::Neutral };
        page = page.child(notice("app-settings-push-notice", tone, text.clone()));
    }

    let enabled = prefs.enabled;
    page = page.child(
        kit::settings_group(
            theme,
            "This server",
            None,
            vec![switch_row(
                theme,
                "app-settings-push-enabled",
                "Notifications",
                &format!("Send alerts from {server} to this {device}."),
                enabled,
                locked,
                move |s: &mut State| s.push_toggle(!enabled),
            )],
        )
        .key("app-settings-push-server"),
    );
    if !enabled {
        return page;
    }

    let kinds = PUSH_KINDS
        .into_iter()
        .map(|kind| {
            let (key, title, hint) = kind_words(kind);
            let on = prefs.kinds.contains(&kind);
            switch_row(
                theme,
                &format!("app-settings-push-{key}"),
                title,
                hint,
                on,
                false,
                move |s: &mut State| s.push_configure(Some(kind), !on),
            )
        })
        .collect();
    let title_on = prefs.include_title;
    let can_test = !push.busy && prefs.device_id.is_some() && reason.is_none();
    let test = if can_test {
        kit::small_button(
            theme,
            "app-settings-push-test",
            None,
            "Send a test",
            kit::Look::Quiet,
            |s: &mut State| s.push_test(),
        )
    } else {
        super::disabled_small_button(theme, "app-settings-push-test", None, "Send a test")
    };
    page.child(
        kit::settings_group(theme, "Notify about", None, kinds).key("app-settings-push-kinds"),
    )
    .child(
        kit::settings_group(
            theme,
            "Content",
            None,
            vec![
                switch_row(
                    theme,
                    "app-settings-push-title",
                    "Show the session title",
                    &format!(
                        "The title then passes through the relay and {stores}. Message text is never sent."
                    ),
                    title_on,
                    false,
                    move |s: &mut State| s.push_configure(None, !title_on),
                ),
                kit::setting_row(theme, "Check that it works", None, Some(test)),
            ],
        )
        .key("app-settings-push-content"),
    )
}
