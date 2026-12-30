//! Step 2 (`UtilityStep.tsx`): the models that work in the background, and who gets that text.
//! The two cards and "Why it matters" are the Settings page's own.

use rune::{El, Tx, col, row, text};

use super::parts;
use crate::model::model_label;
use crate::model::onboarding::rules::api_models;
use crate::model::settings::draft::records_text;
use crate::ui::State;
use crate::ui::app_settings::UtilitySection;
use crate::ui::app_settings::utility::{Panel, UTILITY_INTRO, panel_view, why_it_matters};
use crate::ui::kit::{self, Theme, Tone, focusable, icons};

const PREFIX: &str = "setup-utility";
const KILO_TERMS: &str = "https://kilo.ai/docs/gateway/models-and-providers";
const NVIDIA_TERMS: &str = "https://assets.ngc.nvidia.com/products/api-catalog/legal/NVIDIA%20API%20Trial%20Terms%20of%20Service.pdf";
const GO_TERMS: &str = "https://opencode.ai/docs/go/";
const DEEPSEEK_PRIVACY: &str =
    "https://cdn.deepseek.com/policies/en-US/deepseek-privacy-policy.html";

/// Whether a model answered when asked for one word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Checking,
    Ok,
    Failed,
}

pub(super) fn anchor(section: UtilitySection) -> String {
    format!("{PREFIX}-{}-btn", section.as_str())
}

/// The provider's pages behind a note about where the text goes (`utilityNotes.ts`).
fn note_links(model: &str) -> Vec<(&'static str, &'static str)> {
    let kilo = ("What Kilo says", KILO_TERMS);
    let nvidia = ("NVIDIA’s trial terms", NVIDIA_TERMS);
    if (model.starts_with("kilo/nvidia/") && model.ends_with(":free"))
        || (model.starts_with("kilo/kilo-auto/") && records_text(model))
    {
        return vec![kilo, nvidia];
    }
    if model.starts_with("kilo/") {
        return vec![kilo];
    }
    let (provider, slug) = model.split_once('/').unwrap_or((model, ""));
    if provider == "opencode-go"
        && (slug.starts_with("deepseek-v4.1-flash") || slug.starts_with("deepseek-v4-pro"))
        && !slug.contains("fast")
    {
        return vec![("What OpenCode Go says", GO_TERMS)];
    }
    if provider == "deepseek" {
        return vec![("DeepSeek’s privacy policy", DEEPSEEK_PRIVACY)];
    }
    Vec::new()
}

fn check_line(theme: &Theme, check: Check, reduced_motion: bool) -> El {
    match check {
        Check::Checking => row()
            .w_full()
            .gap(6.0)
            .center_y()
            .role("status")
            .child(kit::spinner_ring(theme, 14.0, theme.accent, reduced_motion))
            .child(
                text("Checking that it answers…")
                    .font(theme.text(12.0, 400.0))
                    .color(theme.muted),
            ),
        Check::Ok => parts::note(theme, Tone::Success, "It answered just now.", 12.0).role("status"),
        Check::Failed => parts::note(
            theme,
            Tone::Warn,
            "It didn’t answer just now. Check your computer’s internet connection or choose another.",
            12.0,
        )
        .role("status"),
    }
}

/// The links of the note and how the check went.
fn extra(s: &State, theme: &Theme, section: UtilitySection, model: &str, reduced: bool) -> El {
    let mut lines = col().w_full().gap(6.0);
    let links = note_links(model);
    if !links.is_empty() {
        let mut bar = row().w_full().gap(8.0).flex_wrap();
        for (label, url) in links {
            bar = bar.child(kit::link_button(
                theme,
                &format!("{PREFIX}-{}-link-{label}", section.as_str()),
                label,
                move |_: &mut State, tx: &mut Tx| {
                    let _ = tx.open_url(url);
                },
            ));
        }
        lines = lines.child(bar);
    }
    if let Some(check) = s.onboarding.checks.get(model) {
        lines = lines.child(check_line(theme, *check, reduced));
    }
    lines
}

fn panel(s: &State, theme: &Theme, section: UtilitySection, reduced_motion: bool) -> El {
    let o = &s.onboarding;
    let value = match section {
        UtilitySection::General => o.general(),
        UtilitySection::Private => o.private(),
    };
    // The person's default model does General work until one is chosen.
    let stand_in = o
        .saved
        .as_ref()
        .filter(|u| u.general.is_none() && !u.general_off)
        .and_then(|_| o.setup.as_ref()?.default_model.as_deref())
        .map(|id| model_label::label(Some(id), &o.models).0);
    let empty = match (section, stand_in) {
        (UtilitySection::Private, _) => {
            "Private work waits: no shortening and no notes until you choose.".to_owned()
        }
        (_, Some(name)) => format!("Your default model {name} does this work."),
        (_, None) => {
            "Until you choose, long chats of General bots aren’t shortened and they keep no notes."
                .to_owned()
        }
    };
    let follows = o.draft.same && o.general().is_some_and(|g| !records_text(&g));
    let shown = value.clone();
    let spec = Panel {
        section,
        prefix: PREFIX,
        value: shown.as_deref(),
        models: &o.models,
        free: o.setup.as_ref().map_or(&[][..], |setup| &setup.free_models),
        loaded: true,
        disabled: o.busy || (section == UtilitySection::Private && follows),
        empty: (empty, false),
        extra: value
            .as_deref()
            .map(|model| extra(s, theme, section, model, reduced_motion)),
    };
    panel_view(
        theme,
        spec,
        move |s: &mut State, tx: &mut Tx| s.open_setup_utility_picker(section, tx),
        move |s: &mut State, model: Option<String>| s.setup_utility_pick(section, model),
    )
}

/// The web's checkbox rows: 44 px on touch, 32 px with a pointer.
#[allow(clippy::too_many_arguments)]
fn check_row(
    theme: &Theme,
    key: &str,
    label: &str,
    hint: Option<&str>,
    mark: Option<El>,
    state: (bool, bool),
    narrow: bool,
    on_press: fn(&mut State),
) -> El {
    let (checked, disabled) = state;
    let square = row()
        .size(16.0, 16.0)
        .shrink_by(0.0)
        .radius(4.0)
        .center()
        .fill(if checked {
            theme.accent
        } else {
            theme.fg.alpha(0.05)
        })
        .border(1.0, if checked { theme.accent } else { theme.border })
        .children(checked.then(|| icons::view(&icons::TICK, 11.0, theme.accent_fg)));
    let mut words = col().grow(1.0).min_w(0.0).child(
        text(label.to_owned())
            .font(theme.text(14.0, 400.0))
            .color(theme.fg)
            .wrap()
            .w_full(),
    );
    if let Some(hint) = hint {
        words = words.child(parts::note(theme, Tone::Neutral, hint, 12.0));
    }
    let body = focusable(row(), theme)
        .key(key.to_owned())
        .w_full()
        .min_h(if narrow { 44.0 } else { 32.0 })
        .gap(10.0)
        .radius(8.0)
        .center_y()
        .role("checkbox")
        .label(format!("{label}: {}", if checked { "On" } else { "Off" }))
        .child(square)
        .children(mark)
        .child(words);
    if disabled {
        body.disabled(true).opacity(0.5)
    } else {
        body.on_press(on_press)
    }
}

pub(super) fn view(s: &State, theme: &Theme, width: f32, reduced_motion: bool) -> El {
    let o = &s.onboarding;
    let narrow = width < 640.0;
    let general = panel(s, theme, UtilitySection::General, reduced_motion);
    let private = panel(s, theme, UtilitySection::Private, reduced_motion);
    let panels = if width < 768.0 {
        col().w_full().gap(12.0).child(general).child(private)
    } else {
        row()
            .w_full()
            .gap(12.0)
            .items_start()
            .child(col().grow(1.0).min_w(0.0).child(general))
            .child(col().grow(1.0).min_w(0.0).child(private))
    };
    let recording = o.general().is_some_and(|g| records_text(&g));
    let mut checks = col().w_full().child(check_row(
        theme,
        "setup-same",
        "Use the same model for both",
        recording.then_some("Not possible with a free model that records what it is sent."),
        None,
        (o.draft.same && !recording, recording),
        narrow,
        |s: &mut State| s.setup_toggle_same(),
    ));
    if o.private().is_some() {
        let tile = row()
            .size(24.0, 24.0)
            .shrink_by(0.0)
            .radius(8.0)
            .center()
            .fill(theme.shades(Tone::Success).pill)
            .border(1.0, theme.shades(Tone::Success).pill_border)
            .child(icons::view(
                &icons::LOCK,
                12.0,
                theme.shades(Tone::Success).ink,
            ));
        checks = checks.child(check_row(
            theme,
            "setup-personal-private",
            "New personal bots use Private",
            None,
            Some(tile),
            (o.draft.personal_private, false),
            narrow,
            |s: &mut State| s.setup_toggle_personal_private(),
        ));
    }
    let mut step = col()
        .w_full()
        .gap(12.0)
        .child(
            text(UTILITY_INTRO)
                .font(theme.text(14.0, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full(),
        )
        .child(why_it_matters(theme, narrow))
        .child(panels)
        .child(checks);
    if api_models(&o.models).is_empty() {
        step = step.child(parts::note(
            theme,
            Tone::Neutral,
            "Claude Code, Codex and Antigravity can’t do this job: mahcode can only run whole chats on them.",
            12.0,
        ));
    }
    step
}
