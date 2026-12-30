//! The General and Private cards, matching `components/utility/*`. The
//! Settings page and the first-start guide share them.

use rune::{Color, El, Icon, Tx, col, el, row, text};

use super::UtilitySection;
use crate::model::model_label;
use crate::model::settings::draft::{is_free_model, is_native_model, records_text};
use crate::model::types::Model;
use crate::ui::State;
use crate::ui::kit::{Theme, focusable, icons, provider_icon, radius, size, space};

pub(crate) const UTILITY_INTRO: &str = "A utility model is a second model that works in the background; your chat itself still goes to the chat\u{2019}s own model.";
const FREE_PRIVATE_WARNING: &str = "This is a free model reached through a gateway and may record text. Check its terms, or choose another for Private.";

/// A small line of state with an icon (`StatusLine.tsx`).
#[derive(Clone, Copy)]
pub(crate) enum Status {
    Calm,
    Ok,
    Waiting,
    Warn,
}

pub(crate) fn status_line(theme: &Theme, status: Status, words: &str) -> El {
    let (icon, ink) = match status {
        Status::Calm => (&icons::INFO, theme.muted),
        Status::Ok => (&icons::CIRCLE_CHECK, theme.success),
        Status::Waiting => (&icons::WAITING, theme.warn),
        Status::Warn => (&icons::TRIANGLE_ALERT, theme.warn),
    };
    row()
        .w_full()
        .gap(6.0)
        .items_start()
        .child(icons::view(icon, 14.0, ink).mt(1.0))
        .child(
            text(words.to_owned())
                .font(theme.text(size::SMALL, 400.0))
                .color(ink)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
}

/// `sectionIdentity.tsx`: the icon and the tile's fill, edge and ink (Tailwind sky and violet).
fn identity(theme: &Theme, section: UtilitySection) -> (&'static Icon, Color, Color) {
    let (icon, base, light, dark) = match section {
        UtilitySection::General => (
            &icons::ZAP,
            Color::srgb_u8(14, 165, 233),
            Color::srgb_u8(3, 105, 161),
            Color::srgb_u8(125, 211, 252),
        ),
        UtilitySection::Private => (
            &icons::LOCK,
            Color::srgb_u8(139, 92, 246),
            Color::srgb_u8(109, 40, 217),
            Color::srgb_u8(196, 181, 253),
        ),
    };
    (icon, base, if theme.dark { dark } else { light })
}

pub(crate) fn section_tile(theme: &Theme, section: UtilitySection, side: f32) -> El {
    let (icon, base, ink) = identity(theme, section);
    row()
        .size(side, side)
        .shrink_by(0.0)
        .radius(10.0)
        .center()
        .fill(base.alpha(0.15))
        .border(1.0, base.alpha(0.25))
        .child(icons::view(icon, side / 2.0, ink))
}

fn section_models(section: UtilitySection, models: &[Model]) -> Vec<&Model> {
    models
        .iter()
        .filter(|m| {
            is_native_model(&m.id) && !(section == UtilitySection::Private && records_text(&m.id))
        })
        .collect()
}

fn suggestions(section: UtilitySection, models: &[Model], free: &[String]) -> Vec<String> {
    let usable = section_models(section, models);
    if section == UtilitySection::General {
        let mut out: Vec<String> = usable
            .iter()
            .filter(|m| !m.id.starts_with("kilo/"))
            .take(2)
            .map(|m| m.id.clone())
            .collect();
        for id in free
            .iter()
            .filter(|id| usable.iter().any(|m| &m.id == *id))
            .take(2)
        {
            if !out.contains(id) {
                out.push(id.clone());
            }
        }
        return out;
    }
    usable
        .into_iter()
        .filter(|m| !is_free_model(&m.id) && !privacy_note(&m.id).1)
        .take(3)
        .map(|m| m.id.clone())
        .collect()
}

fn privacy_note(model: &str) -> (String, bool) {
    if model.starts_with("kilo/nvidia/") && model.ends_with(":free") {
        return (
            "Text is sent to Kilo and on to NVIDIA. NVIDIA offers this model as a free trial: it records what is sent, may use it to improve its products, and asks you not to send personal or confidential information. Not for private or work code.".into(),
            true,
        );
    }
    if model.starts_with("kilo/kilo-auto/") && records_text(model) {
        return (
            "Text is sent to Kilo, which passes it to one of several companies\u{2019} free models, NVIDIA\u{2019}s among them, and the choice changes. Kilo says they may log it and use it to improve their services. Not for private or work code.".into(),
            true,
        );
    }
    if model.starts_with("kilo/") {
        return (
            "Text is sent to Kilo and to the company running the model. Free services may record it. Not for private or work code.".into(),
            true,
        );
    }
    let (provider, slug) = model.split_once('/').unwrap_or((model, ""));
    if provider == "opencode-go"
        && (slug.starts_with("deepseek-v4.1-flash") || slug.starts_with("deepseek-v4-pro"))
        && !slug.contains("fast")
    {
        return (
            "OpenCode Go lists zero retention for this model, under an agreement it renews monthly. Its pages do not say whether text is used for training.".into(),
            false,
        );
    }
    if provider == "deepseek" {
        return (
            "DeepSeek\u{2019}s privacy policy says it may use text to train and improve its models, stores data in China, and gives no fixed time for keeping it.".into(),
            true,
        );
    }
    (
        format!("Text is sent to your \u{201c}{provider}\u{201d} provider, under its terms."),
        false,
    )
}

/// What a General or Private card shows. The Settings page and the first-start guide share it.
pub(crate) struct Panel<'a> {
    pub section: UtilitySection,
    /// Start of the card's element keys.
    pub prefix: &'a str,
    pub value: Option<&'a str>,
    pub models: &'a [Model],
    /// Free models that answer without a key, best first.
    pub free: &'a [String],
    pub loaded: bool,
    pub disabled: bool,
    /// What happens with no model, and whether that means work is waiting.
    pub empty: (String, bool),
    /// Lines under the note about the chosen model.
    pub extra: Option<El>,
}

impl Panel<'_> {
    pub fn anchor(&self) -> String {
        format!("{}-{}-btn", self.prefix, self.section.as_str())
    }
}

/// The picker and, beside it in the same box, the way back to no choice (`ModelControl.tsx`).
#[allow(clippy::too_many_arguments)]
fn control(
    theme: &Theme,
    section: UtilitySection,
    prefix: &str,
    anchor: &str,
    value: Option<&str>,
    models: &[Model],
    disabled: bool,
    open: impl Fn(&mut State, &mut Tx) + Clone + 'static,
    set: impl Fn(&mut State, Option<String>) + Clone + 'static,
) -> El {
    let label = value
        .map(|id| model_label::label(Some(id), models).0)
        .unwrap_or_else(|| "Choose a model".to_owned());
    let mark = value
        .and_then(|id| provider_icon(theme, id, 14.0))
        .unwrap_or_else(|| icons::view(&icons::CHIP, 14.0, theme.muted));
    let mut pick = focusable(row(), theme)
        .key(anchor.to_owned())
        .grow(1.0)
        .min_w(0.0)
        .h(42.0)
        .px(space::M)
        .gap(space::S)
        .center_y()
        .role("button")
        .label(format!("{} model: {label}", section.label()))
        .child(mark)
        .child(
            text(label)
                .font(theme.text(size::UI, 500.0))
                .color(if value.is_some() {
                    theme.fg
                } else {
                    theme.muted
                })
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(icons::view(&icons::CHEVRON_DOWN, 13.0, theme.muted));
    pick = if disabled {
        pick.disabled(true).opacity(0.5)
    } else {
        pick.hover_fill(theme.fg.alpha(0.07)).on_press(open)
    };
    let mut line = row()
        .w_full()
        .h(44.0)
        .center_y()
        .radius(radius::L)
        .fill(theme.fg.alpha(0.045))
        .border(1.0, theme.border)
        .child(pick);
    if value.is_some() {
        let mut clear = focusable(row(), theme)
            .key(format!("{prefix}-{}-clear", section.as_str()))
            .h(42.0)
            .shrink_by(0.0)
            .px(space::M)
            .gap(space::XS)
            .center()
            .border_sides([0.0, 0.0, 0.0, 1.0], theme.border)
            .role("button")
            .label(format!("Clear {} model", section.label()))
            .child(icons::view(&icons::CROSS, 14.0, theme.muted))
            .child(
                text("Clear")
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted),
            );
        clear = if disabled {
            clear.disabled(true).opacity(0.5)
        } else {
            clear
                .hover_fill(theme.fg.alpha(0.07))
                .on_press(move |st: &mut State| set(st, None))
        };
        line = line.child(clear);
    }
    line
}

/// The "good for" tags: the web's icons in the normal text font.
fn tags(theme: &Theme, section: UtilitySection) -> El {
    let good_for: &[(&str, &Icon)] = match section {
        UtilitySection::General => &[
            ("Coding", &icons::CODE),
            ("Public", &icons::EARTH),
            ("Everyday", &icons::COFFEE),
        ],
        UtilitySection::Private => &[
            ("Family", &icons::USERS),
            ("Health", &icons::HEART_PULSE),
            ("Money", &icons::WALLET),
            ("Client work", &icons::BRIEFCASE),
        ],
    };
    let mut line = row().w_full().flex_wrap().gap(6.0);
    for &(words, icon) in good_for {
        line = line.child(
            row()
                .px(space::S)
                .py(space::XS)
                .gap(space::XS)
                .center_y()
                .radius(radius::S)
                .fill(theme.raised)
                .child(icons::view(icon, 14.0, theme.muted))
                .child(
                    text(words)
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.fg),
                ),
        );
    }
    line
}

pub(crate) fn panel_view(
    theme: &Theme,
    spec: Panel<'_>,
    open: impl Fn(&mut State, &mut Tx) + Clone + 'static,
    set: impl Fn(&mut State, Option<String>) + Clone + 'static,
) -> El {
    let anchor = spec.anchor();
    let Panel {
        section,
        prefix,
        value,
        models,
        free,
        loaded,
        disabled,
        empty,
        extra,
    } = spec;
    let tagline = match section {
        UtilitySection::General => "Everyday background work.",
        UtilitySection::Private => "For sensitive text. Never uses General.",
    };
    let usable = section_models(section, models);

    let header = row()
        .w_full()
        .gap(space::M)
        .center_y()
        .child(section_tile(theme, section, 36.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(space::HAIR)
                .child(
                    text(section.label())
                        .font(theme.text(size::CARD, 600.0))
                        .color(theme.fg),
                )
                .child(
                    text(tagline)
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted)
                        .wrap()
                        .w_full(),
                ),
        );

    let control = if !usable.is_empty() || value.is_some() {
        col()
            .w_full()
            .gap(space::XS)
            .child(
                text("MODEL")
                    .font(theme.text(size::TINY, 500.0))
                    .color(theme.muted),
            )
            .child(control(
                theme,
                section,
                prefix,
                &anchor,
                value,
                models,
                disabled,
                open,
                set.clone(),
            ))
    } else {
        let msg = match section {
            UtilitySection::Private => {
                "Add a model from a provider you have a key for, or one on your own computer, to use it here."
            }
            UtilitySection::General => {
                "No model is available yet. Add one under Models & providers."
            }
        };
        row().w_full().child(
            text(msg)
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full(),
        )
    };
    let mut status_col = col().w_full().gap(space::XS);
    if value.is_none() && loaded {
        let (words, waiting) = empty;
        let status = if waiting {
            Status::Waiting
        } else {
            Status::Calm
        };
        status_col = status_col.child(status_line(theme, status, &words));
    } else if let Some(id) = value {
        let (note_text, keeps) = privacy_note(id);
        let warn_color = section == UtilitySection::Private && keeps;
        status_col = status_col.child(
            text(note_text)
                .font(theme.text(size::SMALL, 400.0))
                .color(if warn_color { theme.warn } else { theme.muted })
                .wrap()
                .w_full(),
        );
        if section == UtilitySection::Private && is_free_model(id) {
            status_col = status_col.child(status_line(theme, Status::Warn, FREE_PRIVATE_WARNING));
        }
    }
    status_col = status_col.children(extra);
    let offered = suggestions(section, models, free);
    let mut chips_block = col().w_full().gap(space::XS);
    if !offered.is_empty() {
        let mut chips = row().w_full().flex_wrap().gap(space::XS);
        for (idx, id) in offered.into_iter().enumerate() {
            let active = value == Some(id.as_str());
            let short = model_label::label(Some(&id), models).0;
            let label = if records_text(&id) {
                format!("{short} \u{00b7} records text")
            } else {
                short
            };
            let next_val = if active { None } else { Some(id.clone()) };
            let mut chip = focusable(row(), theme)
                .key(format!("{prefix}-{}-chip-{idx}", section.as_str()))
                .h(30.0)
                .px(space::M)
                .gap(space::XS)
                .center_y()
                .radius(radius::PILL)
                .border(1.0, if active { theme.accent } else { theme.border })
                .fill(if active {
                    theme.accent.alpha(0.10)
                } else {
                    theme.fg.alpha(0.02)
                })
                .role("button")
                .label(label.clone())
                .children(active.then(|| icons::view(&icons::TICK, 12.0, theme.fg)))
                .child(
                    text(label)
                        .font(theme.text(size::SMALL, 400.0))
                        .color(if active { theme.fg } else { theme.muted })
                        .truncate(),
                );
            chip = if disabled {
                chip.disabled(true).opacity(0.5)
            } else {
                let set = set.clone();
                chip.hover_fill(theme.fg.alpha(0.06))
                    .on_press(move |st: &mut State| set(st, next_val.clone()))
            };
            chips = chips.child(chip);
        }
        chips_block = chips_block
            .child(
                text("Suggested")
                    .font(theme.text(size::TINY, 500.0))
                    .color(theme.muted),
            )
            .child(chips);
    }

    let choose_text = match section {
        UtilitySection::General => {
            "Free or cheap is fine, even if the provider keeps or learns from the text. Quality still matters."
        }
        UtilitySection::Private => {
            "Pick a provider whose terms you trust, or a model on your own computer. mahcode can\u{2019}t check what a provider does."
        }
    };

    col()
        .key(format!("{prefix}-panel-{}", section.as_str()))
        .w_full()
        .gap(space::M)
        .padding(space::L)
        .radius(radius::XL)
        .fill(theme.fg.alpha(0.025))
        .border(1.0, theme.border)
        .child(header)
        .child(control)
        .child(status_col)
        .child(el().grow(1.0))
        .children((!offered_empty(models, section, free)).then_some(chips_block))
        .child(
            col()
                .w_full()
                .gap(space::S)
                .pt(space::S)
                .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
                .child(tags(theme, section))
                .child(
                    text(choose_text)
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted)
                        .wrap()
                        .w_full(),
                ),
        )
}

fn offered_empty(models: &[Model], section: UtilitySection, free: &[String]) -> bool {
    suggestions(section, models, free).is_empty()
}
