//! Step 1 (`AiStep.tsx`): what this computer is ready to run, and what the bot will run on.

use rune::{Cursor, El, Tx, col, el, row, text};

use super::parts::{self, Kind};
use super::{Onboarding, connect};
use crate::model::model_label;
use crate::model::onboarding::rules::{Choice, ChoiceId};
use crate::model::onboarding::types::{ConnectPhase, EngineStatus};
use crate::ui::State;
use crate::ui::kit::{self, Prose, Theme, Tone, focusable, icons, provider_icon};

pub(super) const MODEL_KEY: &str = "setup-model";

const INTRO: &str = "Pick what your bot runs on. Claude Code, Codex, and Antigravity use their CLI tools (not the desktop apps) — click Connect to install and sign in.";
const KILO_TERMS: &str = "https://kilo.ai/docs/gateway/models-and-providers";
const NVIDIA_TERMS: &str = "https://assets.ngc.nvidia.com/products/api-catalog/legal/NVIDIA%20API%20Trial%20Terms%20of%20Service.pdf";

fn status(choice: &Choice) -> (&'static str, Tone) {
    match choice.status {
        EngineStatus::Ready => ("Ready", Tone::Success),
        EngineStatus::Installed => ("Installed", Tone::Neutral),
        EngineStatus::SignedOut => ("Not signed in", Tone::Warn),
        EngineStatus::NotFound if choice.id == ChoiceId::Api => ("None yet", Tone::Neutral),
        EngineStatus::NotFound => ("Not installed", Tone::Neutral),
    }
}

/// The one next thing to do, or what picking this means: a markdown line and whether the
/// Connect controls go under it.
fn words(choice: &Choice, looking: bool) -> (String, bool) {
    let status = choice.status;
    if matches!(status, EngineStatus::Ready | EngineStatus::Installed) && choice.models.is_empty() {
        let line = if looking {
            "Looking for its models…"
        } else {
            "No models were listed. Check again in a moment."
        };
        return (line.to_owned(), false);
    }
    let login = |default: &str| {
        let command = choice.login_command.clone().unwrap_or(default.to_owned());
        let place = if command.starts_with("& ") {
            "in PowerShell"
        } else {
            "in a terminal"
        };
        (format!("`{command}` {place}"), command)
    };
    let if_chats_fail = |run: String| format!("If chats fail, run {run} on your computer.");
    match choice.id {
        ChoiceId::ClaudeCode => {
            let (run, _) = login("claude auth login");
            match status {
                EngineStatus::Ready => ("Uses your Claude Code CLI sign-in.".into(), false),
                EngineStatus::SignedOut => (
                    format!("Sets up a 1-year Claude Code token automatically, or run {run}."),
                    true,
                ),
                EngineStatus::Installed => (if_chats_fail(run), false),
                EngineStatus::NotFound => (
                    "Uses the Claude Code CLI (not the desktop app). Click Connect to install and sign in, or see [setup docs](https://code.claude.com/docs/en/setup).".into(),
                    true,
                ),
            }
        }
        ChoiceId::Codex => {
            let (run, _) = login("codex login");
            match status {
                EngineStatus::Ready => ("Uses your Codex CLI sign-in.".into(), false),
                EngineStatus::SignedOut => (format!("Click Connect to sign in, or run {run}."), true),
                EngineStatus::Installed => (if_chats_fail(run), false),
                EngineStatus::NotFound => (
                    "Uses the Codex CLI. Click Connect to install and sign in, or see [setup docs](https://learn.chatgpt.com/docs/codex/cli).".into(),
                    true,
                ),
            }
        }
        ChoiceId::Antigravity => {
            let (run, _) = login("agy login");
            match status {
                EngineStatus::Ready => ("Uses your Antigravity CLI sign-in.".into(), false),
                EngineStatus::SignedOut => (format!("Click Connect to sign in, or run {run}."), true),
                EngineStatus::NotFound => (
                    "Uses the Antigravity CLI (`agy`, not the desktop app). Click Connect to install and sign in, or see [download page](https://antigravity.google/download/).".into(),
                    true,
                ),
                EngineStatus::Installed => (if_chats_fail(run), false),
            }
        }
        ChoiceId::Api if status == EngineStatus::Ready => {
            let count = match choice.models.len() {
                1 => "1 model".to_owned(),
                n => format!("{n} models"),
            };
            (format!("{count} set up. Keys aren’t tested here."), false)
        }
        ChoiceId::Api => (
            "[Add an API key](https://github.com/mahcodeorg/mahcode#providers--configuration) on your computer, restart mahcode, then check again.".into(),
            false,
        ),
        ChoiceId::Free if status != EngineStatus::Ready => {
            ("The free models are turned off or not listed.".into(), false)
        }
        ChoiceId::Free => (
            format!("No account needed. Which company runs a free model can change, and it may log what you send and use it to improve its services, so don’t use these for private or work code ([Kilo]({KILO_TERMS}), [NVIDIA]({NVIDIA_TERMS}))."),
            false,
        ),
    }
}

fn icon(theme: &Theme, id: ChoiceId) -> El {
    match id {
        ChoiceId::Api => icons::view(&icons::KEY_ROUND, 16.0, theme.muted),
        ChoiceId::Free => icons::view(&icons::SPARKLES, 16.0, theme.muted),
        _ => provider_icon(theme, id.as_str(), 16.0).unwrap_or_else(|| el().size(16.0, 16.0)),
    }
}

fn detail(
    o: &Onboarding,
    theme: &Theme,
    choice: &Choice,
    reduced_motion: bool,
    narrow: bool,
) -> El {
    let engine = choice.id.engine();
    let job = engine.and_then(|e| o.jobs.get(&e));
    // Something to read about a job that succeeded, such as an older token.
    if let Some(job) = job
        && job.view.phase == ConnectPhase::Connected
        && let Some(message) = job.view.message.as_deref().filter(|m| !m.is_empty())
    {
        return parts::note(theme, Tone::Warn, message, 12.0).role("status");
    }
    let (line, offers) = words(choice, o.looking());
    let mut body = col().w_full().gap(6.0).child(kit::markdown::<State>(
        theme,
        &format!("setup-{}", choice.id.as_str()),
        &line,
        Prose {
            card: true,
            breaks: false,
        },
    ));
    if offers && let Some(engine) = engine {
        body = body.child(connect::view(o, theme, engine, reduced_motion, narrow));
    }
    body
}

fn card(o: &Onboarding, theme: &Theme, choice: &Choice, reduced_motion: bool, narrow: bool) -> El {
    let checked = o.choice().is_some_and(|c| c.id == choice.id);
    let (label, tone) = status(choice);
    let mark = row()
        .size(16.0, 16.0)
        .shrink_by(0.0)
        .radius(8.0)
        .center()
        .border(1.0, if checked { theme.accent } else { theme.border })
        .children(checked.then(|| el().size(8.0, 8.0).radius(4.0).fill(theme.accent)));
    let mut head = focusable(row(), theme)
        .key(format!("setup-choice-{}", choice.id.as_str()))
        .w_full()
        .min_h(28.0)
        .gap(10.0)
        .radius(8.0)
        .center_y()
        .role("radio")
        .label(format!("{}: {label}", choice.id.title()))
        .a11y_selected(checked)
        .child(mark)
        .child(icon(theme, choice.id))
        .child(
            text(choice.id.title())
                .font(theme.text(14.0, 500.0))
                .color(theme.fg)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(kit::status(theme, tone, label));
    head = if choice.usable {
        let id = choice.id;
        head.cursor(Cursor::Pointer)
            .on_press(move |s: &mut State| s.setup_select(id))
    } else {
        head.disabled(true)
    };
    col()
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(4.0)
        .radius(12.0)
        .fill(if checked {
            theme.accent.alpha(0.05)
        } else {
            theme.panel
        })
        .border(1.0, if checked { theme.accent } else { theme.border })
        .child(head)
        .child(
            row().w_full().pl(26.0).child(
                detail(o, theme, choice, reduced_motion, narrow)
                    .grow(1.0)
                    .min_w(0.0),
            ),
        )
}

pub(super) fn view(s: &State, theme: &Theme, narrow: bool, reduced_motion: bool) -> El {
    let o = &s.onboarding;
    let mut cards = col()
        .key("setup-choices")
        .w_full()
        .gap(6.0)
        .role("radiogroup")
        .label("What your bot runs on");
    let small = parts::detail_theme(theme);
    for choice in &o.choices {
        cards = cards.child(card(o, &small, choice, reduced_motion, narrow));
    }
    let mut bar = row().w_full().gap(8.0).flex_wrap().center_y();
    if o.choice().is_some() {
        let value = o.model();
        let name = value.as_deref().map_or_else(
            || "Choose a model".to_owned(),
            |id| model_label::label(Some(id), &o.models).0,
        );
        let picker = focusable(row(), theme)
            .key(MODEL_KEY)
            .min_h(36.0)
            .min_w(0.0)
            .px(12.0)
            .gap(8.0)
            .radius(8.0)
            .center_y()
            .fill(theme.panel)
            .border(1.0, theme.border)
            .hover_fill(theme.raised)
            .role("button")
            .label(format!("Model: {name}"))
            .on_press(|s: &mut State, tx: &mut Tx| s.open_setup_picker(tx))
            .child(
                value
                    .as_deref()
                    .and_then(|id| provider_icon(theme, id, 14.0))
                    .unwrap_or_else(|| icons::view(&icons::CHIP, 14.0, theme.muted)),
            )
            .child(
                text(name)
                    .font(theme.text(13.0, 500.0))
                    .color(theme.fg)
                    .min_w(0.0)
                    .truncate(),
            )
            .child(icons::view(&icons::CHEVRON_DOWN, 13.0, theme.muted));
        bar = bar.child(
            row()
                .min_w(250.0)
                .grow(1.0)
                .gap(8.0)
                .center_y()
                .child(
                    text("Model")
                        .font(theme.text(14.0, 400.0))
                        .color(theme.muted),
                )
                .child(picker),
        );
    } else {
        bar = bar.child(el().grow(1.0));
    }
    let looking = o.looking();
    let lead = if looking {
        kit::spinner_ring(theme, 14.0, theme.muted, reduced_motion)
    } else {
        icons::view(&icons::REFRESH_CW, 16.0, theme.muted)
    };
    bar = bar.child(parts::sized(
        theme,
        "setup-check-again",
        "Check again",
        Kind::Ghost,
        looking,
        44.0,
        Some(lead),
        |s: &mut State| s.setup_check_again(),
    ));
    col()
        .w_full()
        .gap(8.0)
        .child(
            text(INTRO)
                .font(theme.text(14.0, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full(),
        )
        .child(cards)
        .child(bar)
}
