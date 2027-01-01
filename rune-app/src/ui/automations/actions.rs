//! State transitions and reply handling for the Automations page.

use super::{AutomationRoute, LoadStatus, editor};
use crate::model::automations::{error_message, is_unsupported};
use crate::model::overview::api::Want;
use crate::model::overview::types::Automation;
use crate::model::settings::types::{Command, Reply};
use crate::ui::kit::ToastTone;
use crate::ui::{ActivePage, State};

const RUNS_LIMIT: usize = 20;

/// Public entry point to open the Automations page in the main area.
/// Called by Settings → Automations and by the left rail.
pub fn open_automations_page(s: &mut State) {
    s.open_automations_page();
}

impl State {
    /// Opens the full-page Automations view in the main area.
    pub fn open_automations_page(&mut self) {
        self.app_settings.open = false;
        self.reset_drawer();
        self.overview.list_open = false;
        self.invalidate_combine_result();
        self.active_page = ActivePage::Automations;
        self.overview.sheet.close_now();
        self.telemetry.close();
        self.close_overlays();
        self.memories.open_dropdown = None;
        self.memories.model_picker.open = false;
        self.automations.route = AutomationRoute::List;
        self.automations.menu_open_id = None;
        self.automations.deleting = None;
        self.automations.editor = None;
        refresh(self);
        self.request(Want::Models);
    }

    pub fn close_automations_page(&mut self) {
        self.active_page = ActivePage::Chat;
        self.automations.menu_open_id = None;
        self.automations.deleting = None;
        self.count_session_in_front();
        self.mark_read_if_unread();
    }

    /// The daemon says something changed, or the connection is back.
    pub(in crate::ui) fn automations_changed(&mut self) {
        if self.active_page != ActivePage::Automations {
            return;
        }
        self.preferences.send_global(Command::LoadAutomations);
        if let AutomationRoute::Detail { id } = &self.automations.route {
            let id = id.clone();
            load_runs(self, &id);
        }
    }
}

pub fn refresh(s: &mut State) {
    if s.automations.items.is_empty() && !matches!(s.automations.status, LoadStatus::Ready) {
        s.automations.status = LoadStatus::Loading;
    }
    s.preferences.send_global(Command::LoadAutomations);
    s.preferences.send_global(Command::LoadProjects);
}

pub fn navigate(s: &mut State, route: AutomationRoute) {
    s.automations.menu_open_id = None;
    match &route {
        AutomationRoute::List => {
            s.automations.editor = None;
        }
        AutomationRoute::Detail { id } => {
            s.automations.editor = None;
            load_runs(s, id);
        }
        AutomationRoute::New { from } => {
            let source = from
                .as_deref()
                .and_then(|id| s.automations.find(id))
                .cloned();
            editor::open(s, source.as_ref(), false);
        }
        AutomationRoute::Edit { id } => {
            let source = s.automations.find(id).cloned();
            editor::open(s, source.as_ref(), true);
        }
    }
    s.automations.route = route;
}

pub fn load_runs(s: &mut State, id: &str) {
    let entry = s.automations.runs.entry(id.to_owned()).or_default();
    entry.loading = true;
    entry.error = None;
    s.preferences.send_global(Command::LoadAutomationRuns {
        id: id.to_owned(),
        limit: RUNS_LIMIT,
    });
}

pub fn toggle(s: &mut State, id: String, enabled: bool) {
    if s.automations.busy.contains(&id) {
        return;
    }
    if let Some(item) = s.automations.items.iter_mut().find(|a| a.id == id) {
        item.enabled = enabled;
    }
    s.automations.busy.insert(id.clone());
    s.preferences
        .send_global(Command::ToggleAutomation { id, enabled });
}

pub fn run_now(s: &mut State, id: String) {
    if s.automations.running_now.contains(&id) {
        return;
    }
    s.automations.running_now.insert(id.clone());
    s.preferences.send_global(Command::RunAutomation { id });
}

pub fn ask_delete(s: &mut State, automation: Automation) {
    s.automations.deleting = Some(automation);
}

pub fn cancel_delete(s: &mut State) {
    s.automations.deleting = None;
}

pub fn confirm_delete(s: &mut State) {
    let Some(target) = s.automations.deleting.take() else {
        return;
    };
    s.automations.busy.insert(target.id.clone());
    s.preferences
        .send_global(Command::DeleteAutomation { id: target.id });
}

pub fn open_session(s: &mut State, session_id: String) {
    if let Some(bot_id) = s
        .bots
        .iter()
        .find(|b| b.session_id == session_id)
        .map(|b| b.id.clone())
    {
        s.select(&bot_id);
        return;
    }
    if s.overview.store.session(&session_id).is_some() {
        s.open_managed(&session_id);
    } else {
        s.open_unlisted(&session_id);
    }
}

pub(crate) fn apply_reply(s: &mut State, reply: Reply) {
    match reply {
        Reply::AutomationsLoaded(result) => match result {
            Ok(items) => {
                s.automations.items = items;
                s.automations.status = LoadStatus::Ready;
            }
            Err(err) if is_unsupported(&err) => {
                s.automations.status = LoadStatus::Unsupported;
            }
            Err(err) => {
                s.automations.status = LoadStatus::Error(error_message(&err));
            }
        },
        Reply::ProjectsLoaded(Ok(projects)) => {
            s.automations.projects = projects;
            if let Some(ed) = s.automations.editor.as_mut()
                && ed.project_id.is_empty()
                && s.automations.projects.len() == 1
            {
                ed.project_id = s.automations.projects[0].id.clone();
            }
        }
        Reply::ProjectsLoaded(Err(_)) => {}
        Reply::AutomationSaved { is_edit: _, result } => {
            // The person may have left the editor, or opened another one, in the meantime.
            let waiting = s
                .automations
                .editor
                .as_mut()
                .is_some_and(|ed| std::mem::take(&mut ed.schedule.saving));
            match result {
                Ok(saved) => {
                    let id = saved.id.clone();
                    upsert(&mut s.automations.items, saved);
                    if !waiting {
                        return;
                    }
                    s.automations.editor = None;
                    s.automations.route = AutomationRoute::Detail { id: id.clone() };
                    load_runs(s, &id);
                }
                Err(err) => {
                    let msg = error_message(&err);
                    if !waiting {
                        s.show_toast(
                            format!("Could not save automation: {msg}"),
                            ToastTone::Error,
                        );
                    } else if let Some(ed) = s.automations.editor.as_mut() {
                        if err.code.as_deref() == Some("invalid_schedule") {
                            ed.schedule_error = Some(msg);
                        } else {
                            ed.form_error = Some(msg);
                        }
                    }
                }
            }
        }
        Reply::AutomationToggled { id, result } => {
            s.automations.busy.remove(&id);
            match result {
                Ok(saved) => upsert(&mut s.automations.items, saved),
                Err(err) => {
                    if let Some(item) = s.automations.items.iter_mut().find(|a| a.id == id) {
                        item.enabled = !item.enabled;
                    }
                    s.show_toast(
                        format!("Could not update automation: {}", error_message(&err)),
                        ToastTone::Error,
                    );
                }
            }
        }
        Reply::AutomationDeleted { id, result } => {
            s.automations.busy.remove(&id);
            match result {
                Ok(()) => {
                    let name = s
                        .automations
                        .find(&id)
                        .map(|a| a.name.clone())
                        .unwrap_or_default();
                    s.automations.items.retain(|a| a.id != id);
                    let shown = match &s.automations.route {
                        AutomationRoute::Detail { id: cur } | AutomationRoute::Edit { id: cur } => {
                            *cur == id
                        }
                        _ => false,
                    };
                    if shown {
                        s.automations.route = AutomationRoute::List;
                        s.automations.editor = None;
                    }
                    if !name.is_empty() {
                        s.show_toast(format!("Deleted “{name}”"), ToastTone::Info);
                    }
                }
                Err(err) => {
                    s.show_toast(
                        format!("Could not delete automation: {}", error_message(&err)),
                        ToastTone::Error,
                    );
                }
            }
        }
        Reply::AutomationRan { id, result } => {
            s.automations.running_now.remove(&id);
            match result {
                Ok(run) => {
                    let name = s
                        .automations
                        .find(&id)
                        .map(|a| a.name.clone())
                        .unwrap_or_else(|| "automation".to_owned());
                    let msg = if run.status == "skipped" {
                        format!(
                            "Skipped: {}",
                            run.error.as_deref().unwrap_or("previous run still running")
                        )
                    } else {
                        format!("Started “{name}”")
                    };
                    if let Some(item) = s.automations.items.iter_mut().find(|a| a.id == id) {
                        item.last_run = Some(run.clone());
                    }
                    let entry = s.automations.runs.entry(id.clone()).or_default();
                    if let Some(runs) = entry.runs.as_mut() {
                        runs.retain(|r| r.id != run.id);
                        runs.insert(0, run);
                    }
                    s.show_toast(msg, ToastTone::Info);
                    if matches!(s.automations.route, AutomationRoute::Detail { id: ref cur } if cur == &id)
                    {
                        load_runs(s, &id);
                    }
                }
                Err(err) => {
                    s.show_toast(
                        format!("Could not run automation: {}", error_message(&err)),
                        ToastTone::Error,
                    );
                }
            }
        }
        Reply::AutomationRunsLoaded { id, result } => {
            let entry = s.automations.runs.entry(id).or_default();
            entry.loading = false;
            match result {
                Ok(runs) => {
                    entry.runs = Some(runs);
                    entry.error = None;
                }
                Err(err) => {
                    entry.error = Some(error_message(&err));
                }
            }
        }
        Reply::AutomationSchedulePreviewed { seq, result } => {
            let Some(ed) = s.automations.editor.as_mut() else {
                return;
            };
            if ed.schedule.preview_seq != seq {
                return;
            }
            ed.schedule.preview_loading = false;
            match result {
                Ok(preview) => {
                    ed.schedule.preview_refused = !preview.valid;
                    ed.schedule.preview = Some(preview);
                    ed.schedule.preview_error = None;
                }
                Err(err) => {
                    ed.schedule.preview_refused = err.status == 400;
                    ed.schedule.preview = None;
                    ed.schedule.preview_error = Some(error_message(&err));
                }
            }
        }
        _ => {}
    }
}

fn upsert(items: &mut Vec<Automation>, saved: Automation) {
    if let Some(slot) = items.iter_mut().find(|a| a.id == saved.id) {
        *slot = saved;
    } else {
        items.insert(0, saved);
    }
}
