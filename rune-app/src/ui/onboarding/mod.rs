//! The first-start guide "Set up mahcode" (`frontend/src/components/onboarding/*`): your AI, the
//! utility models, your first bot. It covers the whole window while open. Its state is reset with
//! the server's (`reset_for_server`); `epoch` drops the late answers of a closed guide.

mod ai;
mod connect;
mod logic;
mod parts;
mod utility;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender};

use rune::{El, ScrollSpec, col, row, text};

use super::State;
use super::app_settings::UtilitySection;
use super::kit::{self, Theme, Tone, picker};
use crate::model::onboarding::draft::Draft;
use crate::model::onboarding::rules::{Choice, ChoiceId, default_choice, default_model_for};
use crate::model::onboarding::types::{CliEngine, ConnectView, Setup};
use crate::model::onboarding::worker::{Answered, Asked, execute};
use crate::model::overview::types::UtilityModels;
use crate::model::picker::Catalog;
use crate::model::settings::draft::records_text;
use crate::model::source::Source;
use crate::model::types::Model;

pub use utility::Check;

pub const TITLES: [&str; 3] = ["Your AI", "Utility models", "Your first bot"];

/// A connect job on screen.
pub struct Job {
    pub view: ConnectView,
    /// When to read it again; `None` while no read is wanted.
    pub poll: Poll,
    pub code: rune::TextEdit,
    /// The link the code box belongs to: a new link starts it over.
    pub code_url: String,
    pub sending: bool,
    pub code_error: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Poll {
    #[default]
    Idle,
    /// A read is due from the next frame.
    Wanted,
    Due(f64),
    InFlight,
}

#[derive(Default)]
pub struct Onboarding {
    commands: Option<Sender<Asked>>,
    epoch: u64,
    /// The daemon was asked whether to open, on this connection.
    asked: bool,
    /// The daemon has the guide's routes.
    pub supported: bool,
    pub open: bool,
    /// Where this server's draft is kept; `None` keeps it in memory only.
    pub draft_path: Option<PathBuf>,
    pub draft: Draft,
    pub setup: Option<Setup>,
    pub models: Vec<Model>,
    pub saved: Option<UtilityModels>,
    pub choices: Vec<Choice>,
    pub load_error: bool,
    pub refreshing: bool,
    /// Looks again while an engine has no models yet.
    looks: u8,
    look_at: Option<f64>,
    pub jobs: HashMap<CliEngine, Job>,
    /// Chosen once the models were read again after a sign-in.
    connected_pick: Option<ChoiceId>,
    /// Which copy button says "Copied", and until when.
    copied: Option<(&'static str, Option<f64>)>,
    pub picker: picker::PickerState,
    picker_models: Vec<Model>,
    picker_value: Option<String>,
    target: Target,
    /// How each shown utility model answered.
    pub checks: HashMap<String, Check>,
    checked: HashSet<String>,
    /// Bumped by "Check again": answers of an earlier round are dropped.
    round: u64,
    pub busy: bool,
    pub error: Option<String>,
}

/// What the open model picker chooses.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Target {
    #[default]
    Model,
    Utility(UtilitySection),
}

impl Onboarding {
    pub fn connect(&mut self, commands: Sender<Asked>) {
        self.commands = Some(commands);
    }

    /// The choice on screen: the person's pick while it can be used, else the default.
    pub fn choice(&self) -> Option<&Choice> {
        let picked = self
            .choices
            .iter()
            .find(|c| Some(c.id) == self.draft.choice && c.usable);
        picked.or_else(|| {
            let id = default_choice(&self.choices)?;
            self.choices.iter().find(|c| c.id == id)
        })
    }

    /// The model that choice runs on.
    pub fn model(&self) -> Option<String> {
        let (choice, setup) = (self.choice()?, self.setup.as_ref()?);
        match &self.draft.model {
            Some(model) if choice.models.iter().any(|m| &m.id == model) => Some(model.clone()),
            _ => default_model_for(choice, setup),
        }
    }

    /// The General model on screen: the draft's pick, else the saved one, else a free one.
    pub fn general(&self) -> Option<String> {
        match &self.draft.general {
            Some(picked) => picked.clone(),
            None => {
                let saved = self.saved.as_ref()?;
                saved.general.clone().or_else(|| {
                    let free = &self.setup.as_ref()?.free_models;
                    (!saved.general_off).then(|| free.first().cloned())?
                })
            }
        }
    }

    /// The Private one. A model that records text is never carried into it.
    pub fn private(&self) -> Option<String> {
        if self.draft.same
            && let Some(general) = self.general().filter(|g| !records_text(g))
        {
            return Some(general);
        }
        match &self.draft.private {
            Some(picked) => picked.clone(),
            None => self.saved.as_ref().and_then(|u| u.private.clone()),
        }
        .filter(|m| !records_text(m))
    }

    /// An engine that is there but has no models listed yet.
    fn waiting(&self) -> bool {
        use crate::model::onboarding::types::EngineStatus::{Installed, Ready};
        self.choices.iter().any(|c| {
            c.id.engine().is_some() && matches!(c.status, Ready | Installed) && c.models.is_empty()
        })
    }

    /// Models or sign-ins are still being looked up.
    pub fn looking(&self) -> bool {
        self.refreshing || (self.waiting() && self.looks < logic::RELOOK_TIMES)
    }

    pub fn copied(&self, key: &str) -> bool {
        self.copied.is_some_and(|(k, _)| k == key)
    }
}

/// Answers everything asked so far on this thread: for fixtures and tests.
pub fn serve_pending(state: &mut State, commands: &Receiver<Asked>, source: &Source) {
    while let Ok(asked) = commands.try_recv() {
        if let Some(reply) = execute(source, asked.command) {
            state.apply_onboarding(Answered {
                epoch: asked.epoch,
                reply,
            });
        }
    }
}

fn picker_data(s: &State) -> picker::Data<'_> {
    picker::Data {
        catalog: Catalog {
            models: &s.onboarding.picker_models,
            favorites: s.favorites.as_deref(),
            engines: &s.engines,
        },
        value: s.onboarding.picker_value.as_deref(),
    }
}

fn picker_host() -> picker::Host<State> {
    picker::Host {
        state: |s| &mut s.onboarding.picker,
        data: picker_data,
        change: |s, id, _| s.setup_model_picked(id),
        favorite: State::toggle_favorite,
    }
}

/// Header height: 44 px of button and 8 px above and below.
const HEADER: f32 = 60.0;

pub fn view(
    s: &State,
    theme: &Rc<Theme>,
    width: f32,
    height: f32,
    strip_h: f32,
    reduced_motion: bool,
) -> El {
    let o = &s.onboarding;
    let step = usize::from(o.draft.step.min(2));
    let narrow = width < 640.0;
    let top = theme.insets.strip_top.max(strip_h);
    let header = row()
        .w_full()
        .h(HEADER)
        .shrink_by(0.0)
        .px(16.0)
        .gap(12.0)
        .center_y()
        .window_drag()
        .child(parts::logo(theme))
        .child(
            text(format!("Step {} of {}", step + 1, TITLES.len()))
                .font(theme.text(14.0, 400.0))
                .color(theme.muted)
                .grow(1.0),
        )
        .child(parts::button(
            theme,
            "setup-skip",
            "Skip",
            parts::Kind::Ghost,
            o.busy,
            |s: &mut State| s.skip_setup(),
        ));

    let max_w = if step == 1 { 896.0 } else { 576.0 };
    let mut form = col()
        .key("setup-form")
        .w_full()
        .max_w(max_w)
        .px(16.0)
        .py(12.0)
        .child(
            text(TITLES[step])
                .font(theme.text(20.0, 600.0))
                .color(theme.fg)
                .mb(12.0),
        );
    form = parts::entrance(form, reduced_motion);
    if o.setup.is_none() {
        form = form.child(if o.load_error {
            parts::load_error(theme)
        } else {
            parts::busy_line(theme, "Looking at what this computer has…", reduced_motion)
        });
    } else {
        form = match step {
            0 => form.child(ai::view(s, theme, narrow, reduced_motion)),
            1 => form.child(utility::view(s, theme, width, reduced_motion)),
            _ => form,
        };
        if let Some(error) = &o.error {
            form = form.child(col().w_full().mt(12.0).child(kit::notice(
                theme,
                "setup-error",
                Tone::Danger,
                error.clone(),
            )));
        }
        form = form.child(footer(s, theme, step, reduced_motion));
    }

    let avail = (height - HEADER - top - theme.insets.bottom_or_keyboard()).max(0.0);
    let main = col()
        .key("setup-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(
            col()
                .w_full()
                .min_h(avail)
                .justify_center()
                .child(row().w_full().justify_center().child(form)),
        );

    let mut root = col()
        .key("setup-view")
        .w_full()
        .h_full()
        .fill(theme.canvas)
        .pt(top)
        .pl(theme.insets.left)
        .pr(theme.insets.right)
        .pb(theme.insets.bottom_or_keyboard())
        .on_window_focus(|s: &mut State, focused, _| s.set_focused(focused))
        .children(super::servers::auth_notice(s, theme))
        .child(header)
        .child(main);
    if o.picker.open {
        let anchor = match o.target {
            Target::Model => ai::MODEL_KEY.to_owned(),
            Target::Utility(section) => utility::anchor(section),
        };
        root = root.child(kit::picker::view(
            theme,
            &o.picker,
            picker_data(s),
            picker_host(),
            kit::picker::Frame {
                anchor: &anchor,
                width: kit::picker::frame_width(width, narrow),
                window_height: height,
                sheet: narrow,
            },
        ));
    }
    if let Some(toast) = &s.toast {
        root = root.child(kit::toast_layer(theme, toast, |st: &mut State| {
            st.dismiss_toast();
        }));
    }
    root
}

/// Back on the left, the step's own buttons on the right.
fn footer(s: &State, theme: &Theme, step: usize, reduced_motion: bool) -> El {
    let o = &s.onboarding;
    let busy = o.busy;
    let mut bar = row().w_full().mt(16.0).gap(8.0).flex_wrap().center_y();
    if step > 0 {
        bar = bar.child(parts::button(
            theme,
            "setup-back",
            "Back",
            parts::Kind::Ghost,
            busy,
            |s: &mut State| s.setup_back(),
        ));
    }
    bar = bar.child(rune::el().grow(1.0));
    if step == 0 {
        bar = bar.child(parts::button(
            theme,
            "setup-continue",
            "Continue",
            parts::Kind::Primary,
            s.onboarding.model().is_none(),
            |s: &mut State| s.setup_go(1),
        ));
    }
    if step == 1 {
        let nothing = o.general().is_none() && o.private().is_none();
        let spinner = busy.then(|| kit::spinner_ring(theme, 14.0, theme.accent_fg, reduced_motion));
        bar = bar
            .child(parts::button(
                theme,
                "setup-later",
                "Decide later",
                parts::Kind::Ghost,
                busy,
                |s: &mut State| s.setup_later(),
            ))
            .child(parts::sized(
                theme,
                "setup-continue",
                "Continue",
                parts::Kind::Primary,
                busy || nothing,
                44.0,
                spinner,
                |s: &mut State| s.setup_save_utility(),
            ));
    }
    bar
}
