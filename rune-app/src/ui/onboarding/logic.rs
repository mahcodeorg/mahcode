//! What the guide does: when it opens, what it asks the daemon and what the answers change.

use rune::{Tx, WakeKey};

use super::{Check, Job, Poll, Target};
use crate::model::api::UtilityModelsPatch;
use crate::model::onboarding::draft;
use crate::model::onboarding::rules::{ChoiceId, choices, default_model_for};
use crate::model::onboarding::types::{CliEngine, Code, ConnectPhase, ConnectView, Mark};
use crate::model::onboarding::worker::{Answered, Asked, Command, Facts, Reply};
use crate::model::picker;
use crate::model::settings::draft::{is_native_model, records_text};
use crate::ui::State;
use crate::ui::app_settings::UtilitySection;

/// Model discovery can be slow right after mahcode starts.
const RELOOK_SECS: f64 = 4.0;
pub(super) const RELOOK_TIMES: u8 = 8;
const POLL_SECS: f64 = 1.5;
const COPIED_SECS: f64 = 1.5;
const SETUP_WAKE: WakeKey = WakeKey::new(0x7365_7475_7077_u64);

impl State {
    fn setup_send(&mut self, command: Command) {
        if let Some(commands) = &self.onboarding.commands {
            let _ = commands.send(Asked {
                epoch: self.onboarding.epoch,
                command,
            });
        }
    }

    fn save_setup_draft(&self) {
        if let Some(path) = &self.onboarding.draft_path {
            draft::save(path, Some(&self.onboarding.draft));
        }
    }

    /// The bots are here, so the server is reachable: ask once whether to open.
    pub(crate) fn setup_connected(&mut self) {
        if !self.onboarding.asked && self.onboarding.commands.is_some() {
            self.onboarding.asked = true;
            self.setup_send(Command::Progress);
        }
    }

    /// Opens the guide with the server's saved draft.
    pub fn open_setup(&mut self) {
        let draft = self
            .onboarding
            .draft_path
            .as_deref()
            .map(draft::load)
            .unwrap_or_else(|| self.onboarding.draft.clone());
        let o = &mut self.onboarding;
        o.epoch += 1;
        o.open = true;
        o.draft = draft;
        o.setup = None;
        o.choices.clear();
        o.jobs.clear();
        o.load_error = false;
        o.refreshing = false;
        o.looks = 0;
        o.look_at = None;
        o.connected_pick = None;
        o.picker.open = false;
        o.reset_checks();
        o.busy = false;
        o.error = None;
        self.reset_drawer();
        self.setup_send(Command::Load { refresh: false });
    }

    fn close_setup(&mut self) {
        let o = &mut self.onboarding;
        o.epoch += 1;
        o.open = false;
        o.jobs.clear();
        o.look_at = None;
        o.copied = None;
        o.picker.open = false;
    }

    pub fn skip_setup(&mut self) {
        self.setup_send(Command::Mark(Mark::Skipped));
        if let Some(path) = &self.onboarding.draft_path {
            draft::save(path, None);
        }
        self.onboarding.draft = Default::default();
        self.close_setup();
        self.mark_read_if_unread();
    }

    pub fn retry_setup(&mut self) {
        self.onboarding.load_error = false;
        self.setup_send(Command::Load { refresh: false });
    }

    pub fn setup_check_again(&mut self) {
        self.onboarding.refreshing = true;
        self.onboarding.reset_checks();
        self.onboarding.looks = 0;
        self.onboarding.look_at = None;
        self.setup_send(Command::Load { refresh: true });
    }

    pub fn setup_select(&mut self, id: ChoiceId) {
        let o = &mut self.onboarding;
        let (Some(choice), Some(setup)) =
            (o.choices.iter().find(|c| c.id == id && c.usable), &o.setup)
        else {
            return;
        };
        o.draft.model = default_model_for(choice, setup);
        o.draft.choice = Some(id);
        self.save_setup_draft();
    }

    pub(super) fn open_setup_picker(&mut self, tx: &mut Tx) {
        let Some(choice) = self.onboarding.choice() else {
            return;
        };
        self.onboarding.picker_models = picker::deduplicate(&choice.models);
        self.onboarding.picker_value = self.onboarding.model();
        self.onboarding.target = Target::Model;
        crate::ui::kit::picker::open(self, super::picker_host(), super::ai::MODEL_KEY, tx);
    }

    pub(super) fn setup_model_picked(&mut self, model: String) {
        self.onboarding.picker_value = Some(model.clone());
        match self.onboarding.target {
            Target::Model => {
                self.onboarding.draft.model = Some(model);
                self.save_setup_draft();
            }
            Target::Utility(section) => self.setup_utility_pick(section, Some(model)),
        }
    }

    pub(super) fn open_setup_utility_picker(&mut self, section: UtilitySection, tx: &mut Tx) {
        let o = &self.onboarding;
        let current = match section {
            UtilitySection::General => o.general(),
            UtilitySection::Private => o.private(),
        };
        let private = section == UtilitySection::Private;
        let usable: Vec<_> = o
            .models
            .iter()
            .filter(|m| is_native_model(&m.id) && !(private && records_text(&m.id)))
            .cloned()
            .collect();
        self.onboarding.picker_models = picker::deduplicate(&usable);
        self.onboarding.picker_value = current;
        self.onboarding.target = Target::Utility(section);
        let anchor = super::utility::anchor(section);
        crate::ui::kit::picker::open(self, super::picker_host(), &anchor, tx);
    }

    pub(super) fn setup_utility_pick(&mut self, section: UtilitySection, model: Option<String>) {
        let draft = &mut self.onboarding.draft;
        match section {
            UtilitySection::General => draft.general = Some(model),
            UtilitySection::Private => draft.private = Some(model),
        }
        self.save_setup_draft();
    }

    pub fn setup_toggle_same(&mut self) {
        self.onboarding.draft.same = !self.onboarding.draft.same;
        self.save_setup_draft();
    }

    pub fn setup_toggle_personal_private(&mut self) {
        self.onboarding.draft.personal_private = !self.onboarding.draft.personal_private;
        self.save_setup_draft();
    }

    /// Step 3 without saving anything.
    pub fn setup_later(&mut self) {
        self.onboarding.error = None;
        self.onboarding.draft.step = 2;
        self.onboarding.picker.open = false;
        self.save_setup_draft();
    }

    pub fn setup_save_utility(&mut self) {
        let o = &mut self.onboarding;
        let (general, private) = (o.general(), o.private());
        let personal = if private.is_some() && o.draft.personal_private {
            "private"
        } else {
            "general"
        };
        o.busy = true;
        o.error = None;
        self.setup_send(Command::SaveUtility(UtilityModelsPatch {
            general: Some(general),
            private: Some(private),
            new_project_bots: None,
            new_personal_bots: Some(personal.to_owned()),
        }));
    }

    /// Asks each model shown on step 2 for one word, so a dead one is seen.
    fn check_setup_models(&mut self) -> bool {
        let o = &mut self.onboarding;
        if o.draft.step != 1 || o.setup.is_none() {
            return false;
        }
        let round = o.round;
        let wanted: Vec<String> = [o.general(), o.private()]
            .into_iter()
            .flatten()
            .filter(|id| o.checked.insert(id.clone()))
            .collect();
        for model in &wanted {
            o.checks.insert(model.clone(), Check::Checking);
        }
        let asked = !wanted.is_empty();
        for model in wanted {
            self.setup_send(Command::CheckModel { model, round });
        }
        asked
    }

    /// Stores what was settled along with the step, as the web does.
    pub fn setup_go(&mut self, step: u8) {
        self.onboarding.error = None;
        let choice = self.onboarding.choice().map(|c| c.id);
        let model = self.onboarding.model();
        let draft = &mut self.onboarding.draft;
        (draft.step, draft.choice, draft.model) = (step, choice, model);
        self.onboarding.picker.open = false;
        self.save_setup_draft();
    }

    pub fn setup_back(&mut self) {
        self.setup_go(self.onboarding.draft.step.saturating_sub(1));
    }

    pub fn setup_connect(&mut self, engine: CliEngine) {
        let view = ConnectView::new(engine, ConnectPhase::SigningIn, "Starting…");
        self.onboarding.jobs.insert(engine, Job::new(view));
        self.setup_send(Command::Connect(engine));
    }

    pub fn setup_send_code(&mut self, engine: CliEngine) {
        let Some(job) = self.onboarding.jobs.get_mut(&engine) else {
            return;
        };
        let code = job.code.text.trim().to_owned();
        if code.is_empty() || job.sending {
            return;
        }
        job.sending = true;
        job.code_error = None;
        self.setup_send(Command::ConnectCode(engine, Code(code)));
    }

    pub(super) fn setup_copy(&mut self, key: &'static str, value: String, tx: &mut Tx) {
        tx.copy(value);
        self.onboarding.copied = Some((key, None));
    }

    pub fn apply_onboarding(&mut self, answered: Answered) {
        if let Reply::Progress(result) = answered.reply {
            match result {
                Ok(progress) => {
                    self.onboarding.supported = true;
                    if progress.show && !self.onboarding.open {
                        self.open_setup();
                        self.setup_send(Command::Mark(Mark::Started));
                    }
                }
                // Not reached: ask again with the next list of bots. A 404 is an older daemon.
                Err(refusal) => self.onboarding.asked = refusal.status != 0,
            }
            return;
        }
        if !self.onboarding.open || answered.epoch != self.onboarding.epoch {
            return;
        }
        match answered.reply {
            Reply::Loaded { refresh, result } => self.setup_loaded(refresh, *result),
            Reply::Connect {
                engine,
                polled,
                result,
            } => {
                let view = match result {
                    Ok(view) => view,
                    Err(refusal) => ConnectView::new(
                        engine,
                        ConnectPhase::Failed,
                        if polled {
                            "Lost connection while signing in.".to_owned()
                        } else {
                            refusal.message
                        },
                    ),
                };
                let (phase, poll) = (view.phase, view.phase.running());
                if let Some(job) = self.onboarding.jobs.get_mut(&engine) {
                    job.update(view);
                    job.poll = if poll { Poll::Wanted } else { Poll::Idle };
                    if phase == ConnectPhase::Connected {
                        self.onboarding.connected_pick = Some(engine.into());
                        self.setup_check_again();
                    }
                }
            }
            Reply::Code { engine, result } => {
                if let Some(job) = self.onboarding.jobs.get_mut(&engine) {
                    match result {
                        Ok(view) => {
                            job.code = Default::default();
                            job.update(view);
                        }
                        Err(refusal) => {
                            job.sending = false;
                            job.code_error = Some(refusal.message);
                        }
                    }
                }
            }
            Reply::Checked {
                model,
                round,
                result,
            } => {
                if round == self.onboarding.round {
                    let state = match result {
                        Ok(answer) if answer.ok => Check::Ok,
                        _ => Check::Failed,
                    };
                    self.onboarding.checks.insert(model, state);
                }
            }
            Reply::UtilitySaved(result) => {
                self.onboarding.busy = false;
                match result {
                    Ok(saved) => {
                        self.onboarding.saved = Some(saved);
                        self.setup_later();
                    }
                    Err(error) => {
                        self.onboarding.error =
                            Some(format!("Could not save that choice. {}", sentence(&error)));
                    }
                }
            }
            _ => {}
        }
    }

    fn setup_loaded(&mut self, refresh: bool, result: Result<Facts, String>) {
        let o = &mut self.onboarding;
        if refresh {
            o.refreshing = false;
        }
        match result {
            Ok(facts) => {
                o.choices = choices(&facts.setup, &facts.models);
                o.setup = Some(facts.setup);
                o.models = facts.models;
                o.saved = Some(facts.utility);
                o.load_error = false;
            }
            Err(_) => o.load_error = true,
        }
        if refresh && let Some(id) = o.connected_pick.take() {
            o.draft.choice = Some(id);
            self.save_setup_draft();
        }
    }

    /// The guide's timers: looking for models again, reading a connect job, "Copied".
    pub(crate) fn poll_onboarding(&mut self, clock: f64, tx: &mut Tx) -> bool {
        if !self.onboarding.open {
            return false;
        }
        let mut dirty = self.check_setup_models();
        let mut next: Option<f64> = None;
        let mut soonest = |at: f64| next = Some(next.map_or(at, |n| n.min(at)));

        if self.onboarding.waiting() && self.onboarding.looks < RELOOK_TIMES {
            match self.onboarding.look_at {
                None => {
                    self.onboarding.look_at = Some(clock + RELOOK_SECS);
                    soonest(clock + RELOOK_SECS);
                }
                Some(at) if clock >= at => {
                    self.onboarding.looks += 1;
                    self.onboarding.look_at = None;
                    self.setup_send(Command::Load { refresh: false });
                    dirty = true;
                }
                Some(at) => soonest(at),
            }
        } else {
            self.onboarding.look_at = None;
        }

        let mut due = Vec::new();
        for (engine, job) in &mut self.onboarding.jobs {
            match job.poll {
                Poll::Wanted => {
                    job.poll = Poll::Due(clock + POLL_SECS);
                    soonest(clock + POLL_SECS);
                }
                Poll::Due(at) if clock >= at => {
                    job.poll = Poll::InFlight;
                    due.push(*engine);
                }
                Poll::Due(at) => soonest(at),
                Poll::Idle | Poll::InFlight => {}
            }
        }
        for engine in due {
            self.setup_send(Command::ConnectStatus(engine));
        }

        if let Some((key, until)) = self.onboarding.copied {
            match until {
                None => {
                    self.onboarding.copied = Some((key, Some(clock + COPIED_SECS)));
                    soonest(clock + COPIED_SECS);
                }
                Some(at) if clock >= at => {
                    self.onboarding.copied = None;
                    dirty = true;
                }
                Some(at) => soonest(at),
            }
        }
        if let Some(at) = next {
            tx.wake_at_key(SETUP_WAKE, at);
        }
        dirty
    }
}

/// The daemon's words as a sentence.
fn sentence(error: &str) -> String {
    format!("{}.", error.trim_end_matches('.'))
}

impl super::Onboarding {
    fn reset_checks(&mut self) {
        self.round += 1;
        self.checks.clear();
        self.checked.clear();
    }
}

impl Job {
    fn new(view: ConnectView) -> Self {
        Job {
            view,
            poll: Poll::Idle,
            code: Default::default(),
            code_url: String::new(),
            sending: false,
            code_error: None,
        }
    }

    fn update(&mut self, view: ConnectView) {
        let url = view.sign_in.as_ref().map_or("", |s| s.url.as_str());
        if url != self.code_url {
            self.code_url = url.to_owned();
            self.code = Default::default();
            self.sending = false;
            self.code_error = None;
        }
        self.view = view;
    }
}
