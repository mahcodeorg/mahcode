//! What the hand off card in the chat says (`SessionPane.tsx`, `SummaryProgressCard.tsx`).

use rune::El;

use crate::model::compaction::SummaryProgressStage;
use crate::ui::kit::{self, CondenseStage};
use crate::ui::overview::compaction::to_kit_stage;
use crate::ui::{State, Theme};

const KEY: &str = "handoff-card";

/// The card's words, apart from how they are drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub headline: &'static str,
    pub stage: CondenseStage,
    pub stage_label: &'static str,
    pub detail: String,
    pub warn: bool,
    pub steps: Vec<&'static str>,
    pub active: Option<usize>,
    pub started_ms: Option<i64>,
    pub error: Option<String>,
}

/// The card of the session, if it is being handed off or a run started here failed.
pub fn view_of(s: &State, session_id: &str) -> Option<View> {
    let run = s
        .handoff
        .run
        .as_ref()
        .filter(|r| r.session_id == session_id);
    let active = s.handoff.active.get(session_id);
    if run.is_none() && active.is_none() {
        return None;
    }
    let replacing = run.map_or_else(
        || active.is_some_and(|a| a.override_current),
        |r| r.override_current,
    );
    let headline = if replacing {
        "Replacing this session with a handoff summary"
    } else {
        "Handing off to a new session"
    };
    let finishing = run.is_some_and(|r| r.finishing);
    let chat = s.chats.get(session_id).map(|c| &c.summary_progress);
    let progress = match run {
        Some(r) if r.streamed => Some(&r.progress),
        _ => chat,
    };
    let stage = if finishing {
        CondenseStage::Finishing
    } else {
        to_kit_stage(progress.map_or(SummaryProgressStage::Reading, |p| p.stage()))
    };
    let stage_label = match stage {
        CondenseStage::Finishing if replacing => "Replacing the current session",
        CondenseStage::Finishing => "Creating the new session",
        other => kit::stage_label(other),
    };
    let queued = stage == CondenseStage::Waiting;
    let retry = if queued || finishing {
        None
    } else {
        progress.and_then(|p| p.retry.as_ref())
    };
    let model = run.map(|r| &r.model).or(active.map(|a| &a.model));
    let words = if stage == CondenseStage::Writing {
        kit::words_text(progress.map_or(0, |p| p.words))
    } else {
        None
    };
    let detail = if queued {
        kit::WAITING_FOR_SLOT.to_owned()
    } else if let Some(r) = retry {
        kit::retry_text(r.attempt, r.max_retries, r.retry_in_seconds)
    } else {
        words.unwrap_or_else(|| {
            model
                .filter(|m| !m.is_empty())
                .map_or_else(String::new, |m| format!("Summarizing with {m}"))
        })
    };
    // Only the window that started the run hears that the summary is done.
    let mut steps = vec!["Read", "Write"];
    if run.is_some() {
        steps.push(if replacing { "Replace" } else { "Create" });
    }
    let active_step = match stage {
        CondenseStage::Waiting => None,
        CondenseStage::Reading | CondenseStage::Thinking => Some(0),
        CondenseStage::Writing => Some(1),
        CondenseStage::Finishing => run.map(|_| 2),
    };
    Some(View {
        headline,
        stage,
        stage_label,
        detail,
        warn: queued || retry.is_some(),
        steps,
        active: active_step,
        started_ms: run
            .map(|r| r.started_ms)
            .or_else(|| active.and_then(|a| a.since_ms)),
        error: run.and_then(|r| r.error.clone()),
    })
}

/// The link a "no utility model" message ends in (`ErrorText.tsx`).
fn needs_utility_model(error: &str) -> bool {
    error.contains("Choose a utility model first")
}

pub(in crate::ui) fn card(
    s: &State,
    session_id: &str,
    theme: &Theme,
    narrow: bool,
    reduced_motion: bool,
) -> Option<El> {
    let view = view_of(s, session_id)?;
    if let Some(error) = &view.error {
        let link = needs_utility_model(error).then(|| {
            kit::link_button(
                theme,
                "handoff-card-settings",
                "Open Settings",
                |s: &mut State| {
                    s.open_app_settings(Some(crate::model::app_prefs::SettingsSection::Utility));
                },
            )
        });
        return Some(kit::progress_error(
            theme,
            KEY,
            view.headline,
            error,
            link,
            State::dismiss_handoff_error,
        ));
    }
    let elapsed = view
        .started_ms
        .map(|ms| kit::format_duration((chrono::Utc::now().timestamp_millis() - ms).max(0)));
    // The web offers no Cancel for a hand off.
    Some(kit::progress_card(
        theme,
        kit::ProgressCard {
            key: KEY,
            headline: view.headline,
            stage: view.stage,
            stage_label: view.stage_label,
            elapsed,
            detail: &view.detail,
            warn: view.warn,
            steps: &view.steps,
            active: view.active,
            cancel_label: "Cancel",
            cancel_pending: false,
            footnote: "The chat is locked until the handoff finishes.",
            narrow,
            reduced_motion,
        },
        None::<rune::TxHandler>,
    ))
}
