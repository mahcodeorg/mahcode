//! Relay pairing dialog matching `frontend/src/components/servers/PairScreen.tsx`.

use rune::{
    Align, Beat, Color, El, Key, KeyEvent, ScrollSpec, Sequence, Shadow, Transition, col, row,
    text, text_input,
};

use super::super::kit::{
    self, Dialog, Look, STAGE_IN_SECS, Theme, icons, radius, size, space, spinner_ring,
};
use super::super::{PairStep, State};
use super::form;
use crate::model::auth::now_ms;
use crate::model::relay::{format_sas, parse_pairing_link};

pub const DIALOG_KEY: &str = "pair-dialog";
pub const LINK_KEY: &str = "pair-link";
pub const NAME_KEY: &str = "pair-name";
pub const CONTINUE_KEY: &str = "pair-continue";
pub const CANCEL_KEY: &str = "pair-cancel";
pub const BACK_KEY: &str = "pair-back";
pub const START_KEY: &str = "pair-start";
pub const AGAIN_KEY: &str = "pair-again";
pub const DONE_KEY: &str = "pair-done";

const MIN_BODY_HEIGHT: f32 = 200.0;

const STEP_IN_FRAMES: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(0.0, 4.0),
    Beat::new(STAGE_IN_SECS)
        .opacity(1.0)
        .translate(0.0, 0.0)
        .easing(rune::Easing::EASE_OUT),
];

fn host_of(url: &str) -> String {
    url::Url::parse(url.trim())
        .ok()
        .and_then(|u| {
            let host = u.host_str()?.to_owned();
            Some(match u.port() {
                Some(port) => format!("{host}:{port}"),
                None => host,
            })
        })
        .unwrap_or_else(|| url.to_owned())
}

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

fn area_box(theme: &Theme, focused: bool, input: El) -> El {
    let mut box_el = col()
        .w_full()
        .min_h(96.0)
        .px(space::M)
        .py(space::S)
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

fn info_card(theme: &Theme) -> rune::El {
    col()
        .w_full()
        .px(space::L)
        .py(space::M)
        .gap(space::XS)
        .radius(radius::L)
        .fill(theme.raised.alpha(0.5))
        .border(1.0, theme.border)
}

fn spoken_digits(sas: &str) -> String {
    sas.chars()
        .filter(|c| c.is_ascii_digit())
        .map(|c| c.to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

fn step_key(step: &PairStep) -> &'static str {
    match step {
        PairStep::Enter => "enter",
        PairStep::Confirm(_) => "confirm",
        PairStep::Connecting(_) => "connecting",
        PairStep::Approve { .. } => "approve",
        PairStep::Success { .. } => "success",
        PairStep::Failed { .. } => "failed",
    }
}

fn disabled_accent_button(
    theme: &Theme,
    key: &str,
    icon: Option<&'static rune::Icon>,
    label: &str,
) -> El {
    // Styled with alpha colors instead of `.opacity()` so the dialog stays off layer effects.
    let shades = theme.shades(kit::Tone::Accent);
    let mut btn = row()
        .key(key.to_owned())
        .h(26.0)
        .px(space::M)
        .gap(space::XS)
        .shrink_by(0.0)
        .radius(radius::S)
        .center()
        .role("button")
        .label(label.to_owned())
        .disabled(true)
        .fill(shades.pill.alpha(0.45))
        .border(1.0, shades.pill_border.alpha(0.45));
    if let Some(icon) = icon {
        btn = btn.child(icons::view(icon, 12.0, shades.ink.alpha(0.45)));
    }
    btn.child(
        text(label.to_owned())
            .font(theme.text(size::SMALL, 550.0))
            .color(shades.ink.alpha(0.45)),
    )
}

fn footer_bar(theme: &Theme) -> El {
    row()
        .w_full()
        .px(space::L)
        .py(space::M)
        .gap(space::S)
        .justify_end()
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
}

fn enter_body(s: &State, theme: &Theme, narrow: bool) -> El {
    let flow = s.pairing.as_ref().expect("pairing open");
    let command_chip = row()
        .px(space::XS)
        .py(1.0)
        .radius(radius::S)
        .fill(theme.raised)
        .shrink_by(0.0)
        .child(
            text("mahcode relay pair")
                .font(theme.mono(size::SMALL))
                .color(theme.fg),
        );
    let intro = row()
        .w_full()
        .gap(space::XS)
        .center_y()
        .flex_wrap()
        .child(
            text("Run")
                .font(theme.text(size::UI, 400.0))
                .color(theme.muted),
        )
        .child(command_chip)
        .child(
            text("on the computer, then paste the pairing link it shows.")
                .font(theme.text(size::UI, 400.0))
                .color(theme.muted)
                .wrap()
                .min_w(0.0),
        );

    let mut link_input = text_input(&flow.link_input, theme.mono(size::SMALL))
        .key(LINK_KEY)
        .placeholder("mahcode://pair?v=1&relay=…", theme.faint)
        .color(theme.fg)
        .caret_color(theme.accent)
        .label("Pairing link")
        .w_full()
        .min_h(80.0)
        .return_inserts_newline(false)
        .indent_with_tab(false)
        .on_edit(|st: &mut State| &mut st.pairing.as_mut().expect("pairing open").link_input)
        .on_input_change(|st: &mut State, _| {
            let complete = if let Some(flow) = st.pairing.as_mut() {
                flow.error = None;
                let raw = flow.link_input.text.trim();
                raw.starts_with("mahcode://pair?") && parse_pairing_link(raw, now_ms()).is_ok()
            } else {
                false
            };
            if complete {
                st.review_pairing_link();
            }
        })
        .on_key(|st: &mut State, ev: &KeyEvent, _| {
            if matches!(ev.key, Key::Enter) {
                st.review_pairing_link();
                true
            } else {
                false
            }
        });
    if !narrow {
        link_input = link_input.autofocus();
    }

    let mut body = col()
        .w_full()
        .gap(space::L)
        .child(intro)
        .child(form::labelled_field(
            theme,
            "Pairing link",
            area_box(theme, flow.link_input.focused, link_input),
            None,
            None,
        ));

    if let Some(err) = &flow.error {
        body = body.child(
            text(err.clone())
                .key("pair-error")
                .font(theme.text(size::SMALL, 450.0))
                .color(theme.danger)
                .role("alert")
                .wrap()
                .w_full(),
        );
    }
    body
}

fn confirm_body(s: &State, theme: &Theme, link: &crate::model::relay::PairingLink, now: i64) -> El {
    let flow = s.pairing.as_ref().expect("pairing open");
    let left = flow.seconds_left(now).unwrap_or_else(|| "0:00".to_owned());
    let card = info_card(theme)
        .child(
            row()
                .w_full()
                .gap(space::S)
                .center_y()
                .child(icons::view(&icons::LINK, 14.0, theme.muted))
                .child(
                    text(link.name.clone())
                        .font(theme.text(size::CARD, 500.0))
                        .color(theme.fg)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        )
        .child(
            text(format!("via {}", host_of(&link.relay_url)))
                .font(theme.mono(size::SMALL))
                .color(theme.muted)
                .wrap()
                .w_full(),
        )
        .child(
            text(format!("Link expires in {left}"))
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .w_full(),
        );

    let name_input = text_input(&flow.device_name, theme.text(size::UI, 400.0))
        .key(NAME_KEY)
        .color(theme.fg)
        .caret_color(theme.accent)
        .label("Name for this device")
        .single_line()
        .max_len(64)
        .grow(1.0)
        .min_w(0.0)
        .autofocus()
        .on_edit(|st: &mut State| &mut st.pairing.as_mut().expect("pairing open").device_name)
        .on_key(|st: &mut State, ev: &KeyEvent, _| {
            if matches!(ev.key, Key::Enter) {
                let non_empty = st
                    .pairing
                    .as_ref()
                    .is_some_and(|f| !f.device_name.text.trim().is_empty());
                if non_empty {
                    st.begin_pairing();
                }
                true
            } else {
                false
            }
        });

    col()
        .w_full()
        .gap(space::L)
        .child(card)
        .child(form::labelled_field(
            theme,
            "Name for this device",
            form::field_box(theme, flow.device_name.focused, name_input),
            Some("Shown on the computer when you approve, and in its device list."),
            None,
        ))
        .child(
            text("Only continue if you started this pairing yourself on that computer.")
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full(),
        )
}

fn connecting_body(theme: &Theme, name: &str, reduced_motion: bool) -> El {
    col()
        .w_full()
        .py(32.0)
        .gap(space::M)
        .center()
        .child(spinner_ring(theme, 24.0, theme.muted, reduced_motion))
        .child(
            text(format!("Connecting securely to {name}…"))
                .font(theme.text(size::UI, 400.0))
                .color(theme.muted)
                .align(Align::Center)
                .wrap()
                .w_full(),
        )
}

fn approve_body(
    s: &State,
    theme: &Theme,
    name: &str,
    sas: &str,
    fingerprint: &str,
    now: i64,
    reduced_motion: bool,
) -> El {
    let left = s
        .pairing_seconds_left(now)
        .unwrap_or_else(|| "0:00".to_owned());
    let formatted = format_sas(sas);
    let code_label = format!("Code {}", spoken_digits(&formatted));
    let card = info_card(theme)
        .gap(space::XS)
        .child(
            text("This device's fingerprint")
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .w_full(),
        )
        .child(
            text(fingerprint.to_owned())
                .font(theme.mono(size::UI))
                .color(theme.fg)
                .wrap()
                .w_full(),
        )
        .child(
            text(format!(
                "The computer shows the same fingerprint. Expires in {left}."
            ))
            .font(theme.text(size::SMALL, 400.0))
            .color(theme.muted)
            .pt(space::XS)
            .wrap()
            .w_full(),
        );

    let mut sas_font = theme.mono(36.0);
    sas_font.weight = 600.0;
    let digits: Vec<char> = formatted.chars().filter(|c| c.is_ascii_digit()).collect();
    let mut code_row = row().key("pair-sas-code").center().label(code_label);
    for (idx, digit) in digits.iter().enumerate() {
        let mut cell = row().w(24.0).center().child(
            text(digit.to_string())
                .font(sas_font)
                .color(theme.fg)
                .align(Align::Center),
        );
        if idx == 2 {
            cell = cell.mr(16.0);
        }
        code_row = code_row.child(cell);
    }

    col()
        .w_full()
        .py(space::S)
        .gap(space::L + space::XS)
        .items_center()
        .child(
            text(format!(
                "Enter this code on your computer to approve {name}:"
            ))
            .font(theme.text(size::UI, 400.0))
            .color(theme.muted)
            .align(Align::Center)
            .wrap()
            .w_full(),
        )
        .child(code_row)
        .child(card)
        .child(
            row()
                .w_full()
                .gap(space::S)
                .center()
                .child(spinner_ring(theme, 12.0, theme.muted, reduced_motion))
                .child(
                    text("Waiting for approval…")
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted),
                ),
        )
}

fn success_body(theme: &Theme, name: &str) -> El {
    col()
        .w_full()
        .py(32.0)
        .gap(space::M)
        .center()
        .child(icons::view(&icons::CHECK, 32.0, theme.success))
        .child(
            text(format!("Paired with {name}"))
                .font(theme.text(size::BODY, 500.0))
                .color(theme.fg)
                .align(Align::Center)
                .wrap()
                .w_full(),
        )
        .child(
            text(format!("Added as “{name} (via relay)”."))
                .font(theme.text(size::UI, 400.0))
                .color(theme.muted)
                .align(Align::Center)
                .wrap()
                .w_full(),
        )
}

fn failed_body(theme: &Theme, message: &str) -> El {
    col()
        .w_full()
        .py(32.0)
        .gap(space::M)
        .center()
        .child(icons::view(&icons::CLOSE_CIRCLE, 32.0, theme.danger))
        .child(
            text(message.to_owned())
                .font(theme.text(size::UI, 400.0))
                .color(theme.fg)
                .align(Align::Center)
                .wrap()
                .w_full(),
        )
}

/// Renders the relay pairing dialog when `s.pairing` is `Some`.
pub fn dialog(s: &State, theme: &Theme, narrow: bool, reduced_motion: bool) -> Option<El> {
    let flow = s.pairing.as_ref()?;
    let now = now_ms();

    let (content, footer) = match &flow.step {
        PairStep::Enter => {
            let empty = flow.link_input.text.trim().is_empty();
            let cont = if empty {
                disabled_accent_button(theme, CONTINUE_KEY, None, "Continue")
            } else {
                kit::small_button(
                    theme,
                    CONTINUE_KEY,
                    None,
                    "Continue",
                    Look::Accent,
                    |st: &mut State| {
                        let has_text = st
                            .pairing
                            .as_ref()
                            .is_some_and(|f| !f.link_input.text.trim().is_empty());
                        if has_text {
                            st.review_pairing_link();
                        }
                    },
                )
            };
            let foot = footer_bar(theme)
                .child(kit::small_button(
                    theme,
                    CANCEL_KEY,
                    None,
                    "Cancel",
                    Look::Quiet,
                    |st: &mut State| st.close_pairing(),
                ))
                .child(cont);
            (enter_body(s, theme, narrow), foot)
        }
        PairStep::Confirm(link) => {
            let empty = flow.device_name.text.trim().is_empty();
            let start = if empty {
                disabled_accent_button(theme, START_KEY, Some(&icons::SHIELD), "Pair")
            } else {
                kit::small_button(
                    theme,
                    START_KEY,
                    Some(&icons::SHIELD),
                    "Pair",
                    Look::Accent,
                    |st: &mut State| {
                        let has_name = st
                            .pairing
                            .as_ref()
                            .is_some_and(|f| !f.device_name.text.trim().is_empty());
                        if has_name {
                            st.begin_pairing();
                        }
                    },
                )
            };
            let foot = footer_bar(theme)
                .child(kit::small_button(
                    theme,
                    BACK_KEY,
                    None,
                    "Back",
                    Look::Quiet,
                    |st: &mut State| st.pairing_back(),
                ))
                .child(start);
            (confirm_body(s, theme, link, now), foot)
        }
        PairStep::Connecting(link) => {
            let foot = footer_bar(theme).child(kit::small_button(
                theme,
                CANCEL_KEY,
                None,
                "Cancel",
                Look::Quiet,
                |st: &mut State| st.close_pairing(),
            ));
            (connecting_body(theme, &link.name, reduced_motion), foot)
        }
        PairStep::Approve {
            link,
            sas,
            fingerprint,
        } => {
            let foot = footer_bar(theme).child(kit::small_button(
                theme,
                CANCEL_KEY,
                None,
                "Cancel",
                Look::Quiet,
                |st: &mut State| st.close_pairing(),
            ));
            (
                approve_body(s, theme, &link.name, sas, fingerprint, now, reduced_motion),
                foot,
            )
        }
        PairStep::Success { name } => {
            let foot = footer_bar(theme).child(
                kit::small_button(
                    theme,
                    DONE_KEY,
                    None,
                    "Done",
                    Look::Accent,
                    |st: &mut State| st.close_pairing(),
                )
                .autofocus(),
            );
            (success_body(theme, name), foot)
        }
        PairStep::Failed { message } => {
            let foot = footer_bar(theme)
                .child(kit::small_button(
                    theme,
                    CANCEL_KEY,
                    None,
                    "Close",
                    Look::Quiet,
                    |st: &mut State| st.close_pairing(),
                ))
                .child(kit::small_button(
                    theme,
                    AGAIN_KEY,
                    None,
                    "Use another link",
                    Look::Accent,
                    |st: &mut State| st.pairing_back(),
                ));
            (failed_body(theme, message), foot)
        }
    };

    let body = col()
        .key(format!("pair-step-{}", step_key(&flow.step)))
        .w_full()
        .min_h(MIN_BODY_HEIGHT)
        .px(space::L)
        .pt(if narrow { space::M } else { 0.0 })
        .pb(space::L)
        .transition(Transition::none())
        .child(content);
    let body = if !reduced_motion {
        body.sequence(Sequence::new(STEP_IN_FRAMES))
    } else {
        body
    };

    let body = col()
        .w_full()
        .min_h(0.0)
        .shrink_by(1.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(body);

    Some(kit::sheet_dialog_tx(
        theme,
        Dialog {
            key: DIALOG_KEY,
            title: "Pair with a computer",
            subtitle: None,
            width: 460.0,
            body,
            footer: Some(footer),
        },
        narrow,
        |st: &mut State, _| st.close_pairing(),
    ))
}
