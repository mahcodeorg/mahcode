//! Step 3: the typed bot, its folder, and making the two.

use rune::TextEdit;

use super::{Onboarding, Poll};
use crate::model::onboarding::draft::FolderKind;
use crate::model::onboarding::rules::folder_slug;
use crate::model::onboarding::types::{FolderListing, Mark, NewBot, NewProject};
use crate::model::onboarding::worker::Command;
use crate::model::settings::types::Refusal;
use crate::model::sidebar::api as sidebar_api;
use crate::model::sidebar::worker as sidebar_worker;
use crate::model::types::Bot;
use crate::ui::{Request, State};

/// A typed folder is looked at once typing pauses.
const NOTE_PAUSE_SECS: f64 = 0.4;
const NOT_A_REPOSITORY: &str = "This folder isn’t a git repository. Your bot can still work here; you just won’t see changes to review.";

/// "Choose a folder", over the guide.
#[derive(Default)]
pub struct Browser {
    /// The folder asked for; `None` is the home folder.
    pub path: Option<String>,
    /// Stays on screen while the next one loads.
    pub listing: Option<FolderListing>,
    pub error: Option<String>,
    fell_back: bool,
}

impl Onboarding {
    pub(super) fn fill_bot_fields(&mut self) {
        self.name = TextEdit::new(self.draft.name.clone());
        self.purpose = TextEdit::new(self.draft.purpose.clone());
        self.path = TextEdit::new(self.draft.path.clone());
        self.avatars_from = 0;
        self.folder_note = None;
        self.note_for.clear();
        self.note = Poll::Idle;
        self.browser = None;
        self.pending = None;
    }

    pub fn can_create(&self) -> bool {
        let d = &self.draft;
        !d.name.trim().is_empty()
            && (d.personal || d.folder == FolderKind::New || !d.path.trim().is_empty())
    }
}

impl State {
    /// Copies what was typed into the draft.
    pub(super) fn setup_typed(&mut self) {
        let o = &mut self.onboarding;
        o.draft.name.clone_from(&o.name.text);
        o.draft.purpose.clone_from(&o.purpose.text);
        o.draft.path.clone_from(&o.path.text);
        self.save_setup_draft();
    }

    pub fn setup_set_icon(&mut self, icon: String) {
        self.onboarding.draft.icon = icon;
        self.save_setup_draft();
    }

    pub fn setup_example(&mut self, words: &str) {
        self.onboarding.purpose = TextEdit::new(words.to_owned());
        self.setup_typed();
    }

    pub fn setup_folder_kind(&mut self, kind: FolderKind) {
        self.onboarding.draft.folder = kind;
        self.save_setup_draft();
    }

    pub fn setup_toggle_personal(&mut self) {
        self.onboarding.draft.personal = !self.onboarding.draft.personal;
        self.save_setup_draft();
    }

    /// Where the folder note stands: `Wanted` when it was just cleared or asked for.
    pub(super) fn poll_folder_note(&mut self, clock: f64) -> Poll {
        let o = &mut self.onboarding;
        let d = &o.draft;
        let wanted = if d.step == 2 && !d.personal && d.folder == FolderKind::Existing {
            d.path.trim().to_owned()
        } else {
            String::new()
        };
        if wanted != o.note_for {
            o.note = if wanted.is_empty() {
                Poll::Idle
            } else {
                Poll::Due(clock + NOTE_PAUSE_SECS)
            };
            o.note_for = wanted;
            let cleared = o.folder_note.take().is_some();
            return match o.note {
                Poll::Due(at) if !cleared => Poll::Due(at),
                _ => Poll::Wanted,
            };
        }
        match o.note {
            Poll::Due(at) if clock >= at => {
                o.note = Poll::InFlight;
                let path = o.note_for.clone();
                self.setup_send(Command::FolderNote(path));
                Poll::InFlight
            }
            other => other,
        }
    }

    pub(super) fn setup_folder_note(
        &mut self,
        path: String,
        result: Result<FolderListing, Refusal>,
    ) {
        let o = &mut self.onboarding;
        if path != o.note_for {
            return;
        }
        o.note = Poll::Idle;
        o.folder_note = match result {
            Ok(listing) => (!listing.git).then(|| (NOT_A_REPOSITORY.to_owned(), false)),
            Err(refusal) => Some((refusal.message, true)),
        };
    }

    pub fn setup_browse(&mut self) {
        let start = self.onboarding.draft.path.trim();
        let path = (!start.is_empty()).then(|| start.to_owned());
        self.onboarding.browser = Some(Browser {
            path: path.clone(),
            ..Default::default()
        });
        self.setup_send(Command::Folders(path));
    }

    pub fn setup_open_folder(&mut self, path: String) {
        let Some(browser) = self.onboarding.browser.as_mut() else {
            return;
        };
        browser.path = Some(path.clone());
        browser.error = None;
        self.setup_send(Command::Folders(Some(path)));
    }

    pub fn setup_close_browser(&mut self) {
        self.onboarding.browser = None;
    }

    pub fn setup_use_folder(&mut self) {
        let Some(path) = self
            .onboarding
            .browser
            .as_ref()
            .and_then(|b| b.listing.as_ref())
            .map(|l| l.path.clone())
            .filter(|p| !p.is_empty())
        else {
            return;
        };
        self.onboarding.browser = None;
        self.onboarding.path = TextEdit::new(path);
        self.setup_typed();
    }

    pub(super) fn setup_folders(
        &mut self,
        path: Option<String>,
        result: Result<FolderListing, Refusal>,
    ) {
        let Some(browser) = self.onboarding.browser.as_mut() else {
            return;
        };
        if browser.path != path {
            return;
        }
        match result {
            Ok(listing) => {
                browser.listing = Some(listing);
                browser.error = None;
            }
            // A half-typed path opens at the home folder once instead of failing.
            Err(_) if path.is_some() && !browser.fell_back => {
                browser.fell_back = true;
                browser.path = None;
                self.setup_send(Command::Folders(None));
            }
            Err(refusal) => browser.error = Some(refusal.message),
        }
    }

    /// Project first, then the bot in it; a personal bot needs no project.
    pub fn setup_create(&mut self) {
        let o = &self.onboarding;
        if o.busy || !o.can_create() || o.draft.step != 2 {
            return;
        }
        let d = &o.draft;
        let purpose = Some(d.purpose.trim().to_owned()).filter(|p| !p.is_empty());
        let bot = NewBot {
            name: d.name.trim().to_owned(),
            icon: d.icon.clone(),
            color: "purple".to_owned(),
            description: purpose.clone(),
            instructions: purpose,
            model: o.model(),
        };
        let personal = d.personal;
        let path = (d.folder == FolderKind::Existing).then(|| d.path.trim().to_owned());
        // A second try after a failure must not make a second folder for the same name.
        let key = path
            .clone()
            .unwrap_or_else(|| format!("new:{}", folder_slug(&bot.name)));
        let made = d
            .project
            .as_ref()
            .filter(|p| p.key == key)
            .map(|p| p.id.clone());
        self.onboarding.busy = true;
        self.onboarding.error = None;
        self.onboarding.browser = None;
        if personal {
            self.setup_send(Command::CreateBot {
                project: None,
                body: bot,
            });
        } else if let Some(project) = made {
            self.setup_send(Command::CreateBot {
                project: Some(project),
                body: bot,
            });
        } else {
            let name = if path.is_some() {
                String::new()
            } else {
                bot.name.clone()
            };
            self.onboarding.pending = Some(bot);
            self.setup_send(Command::CreateProject {
                key,
                body: NewProject { name, path },
            });
        }
    }

    pub(super) fn setup_project_made(&mut self, key: String, result: Result<String, Refusal>) {
        let Some(body) = self.onboarding.pending.take() else {
            return;
        };
        match result {
            Ok(id) => {
                self.onboarding.draft.project = Some(crate::model::onboarding::draft::Made {
                    key,
                    id: id.clone(),
                });
                self.save_setup_draft();
                self.setup_send(Command::CreateBot {
                    project: Some(id),
                    body,
                });
            }
            Err(refusal) => self.setup_create_failed(&refusal),
        }
    }

    pub(super) fn setup_bot_made(&mut self, result: Result<Bot, Refusal>) {
        let bot = match result {
            Ok(bot) => bot,
            Err(refusal) => return self.setup_create_failed(&refusal),
        };
        self.setup_send(Command::Mark(Mark::Completed));
        self.finish_setup();
        let id = bot.id.clone();
        self.bots.retain(|b| b.id != id);
        self.bots.push(bot);
        self.sort_bots();
        self.select(&id);
        self.onboarding.focus_composer = true;
        self.ask(Request::Bots);
        self.sidebar
            .ask(sidebar_worker::Command::Fetch(sidebar_api::Want::Projects));
        self.sidebar
            .ask(sidebar_worker::Command::Fetch(sidebar_api::Want::Sessions));
    }

    fn setup_create_failed(&mut self, refusal: &Refusal) {
        let words = format!(
            "{} {}",
            refusal.code.as_deref().unwrap_or_default(),
            refusal.message
        )
        .to_lowercase();
        // The remembered project may be gone; make or find it again next time.
        if words.contains("project not found") || words.contains("project_not_found") {
            self.onboarding.draft.project = None;
            self.save_setup_draft();
        }
        self.onboarding.busy = false;
        self.onboarding.error = Some(format!(
            "Could not create the bot. {}. Your choices are kept; try again.",
            refusal.message.trim_end_matches('.')
        ));
    }
}
