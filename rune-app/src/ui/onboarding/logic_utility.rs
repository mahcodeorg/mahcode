//! Step 2's picks, checks and saving.

use rune::Tx;

use super::{Check, Target};
use crate::model::api::UtilityModelsPatch;
use crate::model::onboarding::worker::Command;
use crate::model::picker;
use crate::model::settings::draft::{is_native_model, records_text};
use crate::ui::State;
use crate::ui::app_settings::UtilitySection;

impl State {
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
    pub(super) fn check_setup_models(&mut self) -> bool {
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
}
