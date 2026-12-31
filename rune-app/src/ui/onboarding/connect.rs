//! A running Connect (`ConnectSteps.tsx`): the sign-in page, the one-time code, pasting a code.

use rune::{El, TextEdit, Tx, col, row, text, text_input};

use super::parts::{self, Kind};
use super::{Job, Onboarding};
use crate::model::onboarding::types::{CliEngine, ConnectPhase, SignIn};
use crate::ui::State;
use crate::ui::kit::{self, Theme, Tone, icons};

/// The Connect button and, under it, what the job asks of the person or why it failed.
pub(super) fn view(
    o: &Onboarding,
    theme: &Theme,
    engine: CliEngine,
    reduced_motion: bool,
    narrow: bool,
) -> El {
    let job = o.jobs.get(&engine);
    let connecting = job.is_some_and(|j| j.view.phase.running());
    let key = format!("setup-connect-{}", engine.as_str());
    let control = if connecting {
        row().h(30.0).center_y().child(kit::loading_line(
            theme,
            &key,
            "Connecting…",
            reduced_motion,
        ))
    } else {
        parts::sized(
            theme,
            &key,
            "Connect",
            Kind::Primary,
            false,
            30.0,
            Some(icons::view(&icons::PLUG, 14.0, theme.accent_fg)),
            move |s: &mut State| s.setup_connect(engine),
        )
    };
    let mut body = col().w_full().gap(6.0).child(row().child(control));
    let Some(job) = job else {
        return body;
    };
    let message = job.view.message.as_deref().filter(|m| !m.is_empty());
    if connecting {
        if let Some(message) = message {
            body = body.child(parts::note(theme, Tone::Neutral, message, 12.0).role("status"));
        }
        if let Some(sign_in) = job.view.sign_in.as_ref().filter(|s| s.safe()) {
            body = body.child(steps(o, theme, engine, job, sign_in, narrow));
        }
    } else if job.view.phase == ConnectPhase::Failed
        && let Some(message) = message
    {
        body = body.child(parts::note(theme, Tone::Danger, message, 11.0).role("alert"));
    }
    body
}

fn copy_button(
    o: &Onboarding,
    theme: &Theme,
    key: &'static str,
    label: &str,
    value: String,
    height: f32,
) -> El {
    let copied = o.copied(key);
    let icon = if copied { &icons::TICK } else { &icons::COPY };
    let ink = if copied { theme.success } else { theme.fg };
    parts::sized(
        theme,
        key,
        if copied { "Copied" } else { label },
        Kind::Secondary,
        false,
        height,
        Some(icons::view(icon, 14.0, ink)),
        move |s: &mut State, tx: &mut Tx| s.setup_copy(key, value.clone(), tx),
    )
}

fn steps(
    o: &Onboarding,
    theme: &Theme,
    engine: CliEngine,
    job: &Job,
    sign_in: &SignIn,
    narrow: bool,
) -> El {
    let height = if narrow { 44.0 } else { 34.0 };
    let url = sign_in.url.clone();
    let open = parts::sized(
        theme,
        "setup-open-link",
        "Open sign-in page",
        Kind::Secondary,
        false,
        height,
        Some(icons::view(&icons::EXTERNAL, 14.0, theme.fg)),
        move |_: &mut State, tx: &mut Tx| {
            let _ = tx.open_url(&url);
        },
    );
    let mut steps = col()
        .key("setup-sign-in")
        .w_full()
        .gap(8.0)
        .padding(10.0)
        .radius(8.0)
        .fill(theme.fg.alpha(0.04))
        .border(1.0, theme.border)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .flex_wrap()
                .center_y()
                .child(open)
                .child(copy_button(
                    o,
                    theme,
                    "setup-copy-link",
                    "Copy link",
                    sign_in.url.clone(),
                    height,
                )),
        );
    if let Some(code) = sign_in.user_code.as_deref().filter(|c| !c.is_empty()) {
        steps = steps.child(
            row()
                .w_full()
                .gap(8.0)
                .flex_wrap()
                .center_y()
                .child(
                    text("Enter this one-time code there:")
                        .font(theme.text(12.0, 400.0))
                        .color(theme.muted),
                )
                .child(
                    row()
                        .px(8.0)
                        .py(4.0)
                        .radius(4.0)
                        .fill(theme.raised)
                        .child(text(code.to_owned()).font(theme.mono(14.0)).color(theme.fg)),
                )
                .child(copy_button(
                    o,
                    theme,
                    "setup-copy-code",
                    "Copy code",
                    code.to_owned(),
                    height,
                )),
        );
    }
    if sign_in.this_computer_only {
        steps = steps.child(parts::note(
            theme,
            Tone::Neutral,
            "This link only works in a browser on the computer running mahcode.",
            12.0,
        ));
    }
    if sign_in.accepts_code {
        steps = steps.child(paste(theme, engine, job, height));
    }
    steps
}

fn code_edit(s: &mut State, engine: CliEngine) -> &mut TextEdit {
    match s.onboarding.jobs.get_mut(&engine) {
        Some(job) => &mut job.code,
        // The job is gone only when the box is too. A code never goes anywhere else.
        None => &mut s.onboarding.stray_code,
    }
}

/// Enter sends the code and nothing else.
fn paste(theme: &Theme, engine: CliEngine, job: &Job, height: f32) -> El {
    let input = text_input(
        &job.code,
        theme.mono(if height > 40.0 { 16.0 } else { 12.0 }),
    )
    .key("setup-code")
    .color(theme.fg)
    .caret_color(theme.accent)
    .label("Sign-in code")
    .single_line()
    .grow(1.0)
    .min_w(0.0)
    .on_edit(move |s: &mut State| code_edit(s, engine))
    .on_submit(move |s: &mut State, _: &mut Tx| s.setup_send_code(engine));
    let field = row()
        .grow(1.0)
        .min_w(0.0)
        .min_h(height)
        .px(10.0)
        .radius(8.0)
        .center_y()
        .fill(theme.canvas)
        .border(
            1.0,
            if job.code.focused {
                theme.accent
            } else {
                theme.border
            },
        )
        .child(input);
    let send = parts::sized(
        theme,
        "setup-send-code",
        if job.sending {
            "Sending…"
        } else {
            "Send code"
        },
        Kind::Secondary,
        job.sending || job.code.text.trim().is_empty(),
        height,
        None,
        move |s: &mut State| s.setup_send_code(engine),
    );
    let mut body = col()
        .w_full()
        .gap(4.0)
        .child(parts::note(
            theme,
            Tone::Neutral,
            "After signing in, paste the code the page shows:",
            12.0,
        ))
        .child(row().w_full().gap(8.0).child(field).child(send));
    if let Some(error) = &job.code_error {
        body = body.child(parts::note(theme, Tone::Danger, error, 12.0).role("alert"));
    }
    body
}
