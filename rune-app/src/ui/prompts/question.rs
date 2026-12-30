//! Question prompt card, matching `QuestionPrompt` in `Prompts.tsx`.

use rune::{Color, El, ScrollSpec, TextEdit, Tx, col, el, row, text, text_input};

use crate::model::answer::{compose_answer, initial_selected};
use crate::ui::kit::{self, Theme, Tone, icons, radius, size, space};
use crate::ui::state::{PendingQuestion, QuestionDraft, State};

pub(super) fn card(
    session_id: &str,
    q: &PendingQuestion,
    draft: Option<&QuestionDraft>,
    theme: &Theme,
    narrow: bool,
) -> El {
    let shades = theme.shades(Tone::Accent);
    let pad = if narrow { space::M } else { space::L };
    let selected = draft.map_or_else(
        || initial_selected(&q.options, q.multi),
        |d| d.selected.clone(),
    );
    let free_text_edit = draft.map(|d| &d.free_text);
    let free_text_str = free_text_edit.map_or("", |e| e.text.as_str());
    let answer = compose_answer(&q.options, &selected, free_text_str);
    let can_submit = !answer.trim().is_empty();

    let header = row()
        .w_full()
        .gap(space::S)
        .child(el().pt(2.0).shrink_by(0.0).child(icons::view(
            &icons::HELP_CIRCLE,
            16.0,
            theme.accent,
        )))
        .child(
            text(q.question.clone())
                .font(theme.text(size::UI, 500.0))
                .color(theme.fg)
                .wrap()
                .grow(1.0)
                .min_w(0.0)
                .selectable(true)
                .selection_color(theme.selection),
        );

    // Single scroll container for the question, options, and text field so the Submit button
    // always remains visible without scrolling, even with 10 options on 390x844 + keyboard.
    let body_max_h = if narrow {
        if theme.insets.keyboard > 0.0 {
            150.0
        } else {
            280.0
        }
    } else {
        360.0
    };
    let mut body_scroll = col()
        .key(format!("prompt-q-body-{}", q.call_id))
        .w_full()
        .gap(space::M)
        .max_h(body_max_h)
        .scroll(ScrollSpec::default())
        .child(header);

    if !q.options.is_empty() {
        let mut list = col()
            .key(format!("prompt-q-options-{}", q.call_id))
            .w_full()
            .gap(6.0)
            .role(if q.multi { "group" } else { "radiogroup" });
        for (index, option) in q.options.iter().enumerate() {
            let on = selected.contains(&index);
            let sid = session_id.to_owned();
            let cid = q.call_id.clone();
            let indicator = option_indicator(theme, q.multi, on);
            let mut title_row = row().w_full().gap(space::S).center_y().child(
                text(option.label.clone())
                    .font(theme.text(size::UI, 500.0))
                    .color(theme.fg)
                    .wrap()
                    .min_w(0.0),
            );
            if option.recommended {
                title_row = title_row.child(
                    text("recommended")
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.accent)
                        .shrink_by(0.0),
                );
            }
            let mut body = col().grow(1.0).min_w(0.0).gap(2.0).child(title_row);
            if !option.description.is_empty() {
                body = body.child(
                    text(option.description.clone())
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted)
                        .wrap()
                        .w_full(),
                );
            }
            let btn = kit::focusable(row(), theme)
                .key(format!("prompt-q-opt-{}-{index}", q.call_id))
                .w_full()
                .min_h(44.0)
                .gap(space::M)
                .px(space::M)
                .py(space::S)
                .radius(radius::M)
                .border(1.0, if on { theme.accent } else { theme.border })
                .fill(if on {
                    theme.canvas
                } else {
                    theme.canvas.alpha(0.6)
                })
                .hover_fill(theme.canvas)
                .role(if q.multi { "checkbox" } else { "radio" })
                .label(option.label.clone())
                .on_press(move |s: &mut State| s.toggle_question_option(&sid, &cid, index))
                .child(indicator)
                .child(body);
            list = list.child(btn);
        }
        body_scroll = body_scroll.child(list);
    }

    let empty_edit = TextEdit::default();
    let edit_ref = free_text_edit.unwrap_or(&empty_edit);
    let input_size = if narrow { 16.0 } else { size::UI };
    let sid_edit = session_id.to_owned();
    let call_id_edit = q.call_id.clone();
    let submit_key_focus = format!("prompt-q-submit-{}", q.call_id);
    let mut input = text_input(edit_ref, theme.text(input_size, 400.0))
        .key(format!("prompt-q-input-{}", q.call_id))
        .placeholder("Type your own answer (optional)", theme.faint)
        .color(theme.fg)
        .caret_color(theme.accent)
        .label("Type your own answer (optional)")
        .w_full()
        .min_h(52.0)
        .max_h(100.0)
        .return_inserts_newline(true)
        .indent_with_tab(false)
        .on_edit(move |s: &mut State| {
            let chat = s.chats.entry(sid_edit.clone()).or_default();
            if chat
                .question
                .as_ref()
                .is_none_or(|cur| cur.call_id != call_id_edit)
            {
                return &mut chat.stale_question_edit;
            }
            let draft = chat.question_draft.get_or_insert_with(|| {
                let selected = chat
                    .question
                    .as_ref()
                    .map_or_else(Vec::new, |cur| initial_selected(&cur.options, cur.multi));
                QuestionDraft {
                    call_id: call_id_edit.clone(),
                    selected,
                    free_text: TextEdit::default(),
                }
            });
            &mut draft.free_text
        });
    if narrow {
        input = input.on_focus_within_change(move |_: &mut State, focused, tx: &mut Tx| {
            if focused {
                tx.scroll_into_view(&submit_key_focus);
            }
        });
    }
    let input_box = col()
        .key(format!("prompt-q-input-box-{}", q.call_id))
        .w_full()
        .px(space::M)
        .py(space::S)
        .radius(radius::M)
        .fill(theme.canvas)
        .border(
            1.0,
            if edit_ref.focused {
                theme.accent
            } else {
                theme.border
            },
        )
        .child(input);
    body_scroll = body_scroll.child(input_box);

    let mut card = col()
        .key(format!("prompt-question-{}", q.call_id))
        .w_full()
        .gap(space::M)
        .padding(pad)
        .radius(radius::L)
        .fill(shades.wash)
        .border(1.0, shades.wash_border)
        .child(body_scroll);

    if q.offline_error {
        card = card.child(
            text("Offline — could not send. Try again when connected.")
                .key(format!("prompt-q-offline-{}", q.call_id))
                .font(theme.text(size::SMALL, 450.0))
                .color(theme.danger)
                .wrap()
                .w_full(),
        );
    }

    let sid_btn = session_id.to_owned();
    let cid_btn = q.call_id.clone();
    let submit_key = format!("prompt-q-submit-{}", q.call_id);
    let submit_btn = if can_submit {
        kit::focusable(row(), theme)
            .key(submit_key)
            .h(32.0)
            .px(space::L)
            .radius(radius::M)
            .center()
            .role("button")
            .label("Submit answer")
            .fill(theme.accent)
            .on_press(move |s: &mut State| s.answer_question(&sid_btn, &cid_btn))
            .child(
                text("Submit answer")
                    .font(theme.text(size::UI, 600.0))
                    .color(theme.accent_fg),
            )
    } else {
        row()
            .key(submit_key)
            .h(32.0)
            .px(space::L)
            .radius(radius::M)
            .center()
            .role("button")
            .label("Submit answer")
            .disabled(true)
            .fill(theme.accent.alpha(0.35))
            .child(
                text("Submit answer")
                    .font(theme.text(size::UI, 600.0))
                    .color(theme.accent_fg.alpha(0.6)),
            )
    };

    card.child(
        row()
            .key(format!("prompt-q-actions-{}", q.call_id))
            .w_full()
            .justify_end()
            .child(submit_btn),
    )
}

fn option_indicator(theme: &Theme, multi: bool, on: bool) -> El {
    let outer_radius = if multi { 4.0 } else { 8.0 };
    let mut box_el = row()
        .mt(2.0)
        .size(16.0, 16.0)
        .shrink_by(0.0)
        .center()
        .radius(outer_radius)
        .border(1.0, if on { theme.accent } else { theme.faint })
        .fill(if on { theme.accent } else { Color::TRANSPARENT });
    if on {
        let inner = if multi {
            el().size(8.0, 8.0).radius(2.0).fill(theme.accent_fg)
        } else {
            el().size(6.0, 6.0).radius(3.0).fill(theme.accent_fg)
        };
        box_el = box_el.child(inner);
    }
    box_el
}
