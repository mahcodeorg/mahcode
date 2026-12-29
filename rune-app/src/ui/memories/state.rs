//! State transitions and command/reply handling for the Memories page.

use rune::{TextEdit, Tx};

use super::kit::ToastTone;
use super::{MemoriesDropdown, MemorySubTab};
use crate::model::settings::draft::is_native_model;
use crate::model::settings::memory::{
    CreateMemoryInput, MEMORIES_FETCH_LIMIT, MemoryKind, MemoryRecord, MemoryScope, MemoryStatus,
    ReflectionSettings, UpdateMemoryInput, build_memories_query, has_running_reflection,
    is_settings_dirty, run_now_disabled_reason,
};
use crate::model::settings::types::{Command, Reply};
use crate::model::types::Model;
use crate::ui::{ActivePage, State};

impl State {
    /// Opens the full-pane Memories page and loads reflection settings, runs, and memories.
    pub fn open_memories_page(&mut self) {
        self.active_page = ActivePage::Memories;
        self.automations.open = false;
        self.app_settings.open = false;
        self.memories.open_dropdown = None;
        self.memories.model_picker.open = false;
        if self.memories.new_project_id.is_empty()
            && let Some(first) = self.sidebar.store.projects.first()
        {
            self.memories.new_project_id = first.id.clone();
        }
        self.load_memory_reflection();
        self.load_memories();
    }

    pub fn close_memories_page(&mut self) {
        self.active_page = ActivePage::Chat;
        self.memories.open_dropdown = None;
        self.memories.model_picker.open = false;
        self.mark_read_if_unread();
    }

    /// Re-reads the open Memories page when the connection returns.
    pub(in crate::ui) fn memories_changed(&mut self) {
        if self.active_page != ActivePage::Memories {
            return;
        }
        self.load_memory_reflection();
        self.load_memories();
    }

    pub fn set_memories_sub_tab(&mut self, tab: MemorySubTab) {
        self.memories.sub_tab = tab;
        self.memories.open_dropdown = None;
        self.memories.model_picker.open = false;
    }

    pub fn load_memory_reflection(&mut self) {
        self.memories.reflection_loading = true;
        self.memories.reflection_error = None;
        self.preferences.send_global(Command::LoadMemoryReflection);
    }

    pub fn load_memories(&mut self) {
        self.memories.memories_loading = true;
        self.memories.memories_error = None;
        let query = build_memories_query(&self.memories.filter, MEMORIES_FETCH_LIMIT);
        self.preferences
            .send_global(Command::LoadMemories { query });
    }

    pub fn set_reflection_enabled(&mut self, enabled: bool) {
        self.memories.draft.enabled = enabled;
    }

    pub fn set_reflection_expose_to_agents(&mut self, expose: bool) {
        self.memories.draft.expose_to_agents = expose;
    }

    pub fn set_reflection_model(&mut self, model: Option<String>) {
        self.memories.draft.model = model;
        self.memories.model_picker.open = false;
    }

    pub fn clear_reflection_model(&mut self) {
        self.memories.draft.model = None;
    }

    pub fn sync_reflection_text_fields(&mut self) {
        self.memories.draft.run_at = self.memories.run_at_edit.text.trim().to_owned();
        if let Ok(n) = self.memories.min_idle_edit.text.trim().parse::<u32>() {
            self.memories.draft.min_idle_minutes = n;
        }
        if let Ok(n) = self.memories.max_sessions_edit.text.trim().parse::<u32>() {
            self.memories.draft.max_sessions_per_run = n;
        }
    }

    pub fn open_reflection_model_picker(&mut self, tx: &mut Tx) {
        self.memories.open_dropdown = None;
        let mut choices: Vec<Model> = self
            .choices
            .iter()
            .filter(|m| is_native_model(&m.id))
            .cloned()
            .collect();
        if choices.is_empty() {
            choices = self
                .app_settings
                .models_catalog
                .iter()
                .filter(|m| is_native_model(&m.id))
                .map(|m| Model {
                    id: m.id.clone(),
                    name: m.name.clone(),
                    provider: m.provider.clone(),
                    context_window: m.context_window_tokens,
                    reasoning: m.reasoning,
                    ..Default::default()
                })
                .collect();
        }
        self.memories.model_choices = choices;
        crate::ui::kit::picker::open(
            self,
            super::reflection::picker_host(),
            super::reflection::MODEL_ANCHOR_KEY,
            tx,
        );
    }

    pub fn save_memory_settings(&mut self) {
        self.sync_reflection_text_fields();
        if self.memories.saving
            || self.memories.reflection_loading
            || !is_settings_dirty(&self.memories.saved, &self.memories.draft)
        {
            return;
        }
        self.memories.saving = true;
        self.memories.reflection_error = None;
        self.preferences
            .send_global(Command::SaveMemorySettings(self.memories.draft.clone()));
    }

    pub fn trigger_memory_reflection(&mut self) {
        if self.memories.reflection_loading
            || run_now_disabled_reason(
                &self.memories.draft,
                &self.memories.saved,
                self.memories.running,
            )
            .is_some()
        {
            return;
        }
        self.memories.reflection_error = None;
        self.preferences
            .send_global(Command::TriggerMemoryReflection);
    }

    pub fn toggle_add_memory(&mut self) {
        self.memories.adding = !self.memories.adding;
        self.memories.submitting = false;
        self.memories.open_dropdown = None;
        if self.memories.adding
            && self.memories.new_project_id.is_empty()
            && let Some(first) = self.sidebar.store.projects.first()
        {
            self.memories.new_project_id = first.id.clone();
        }
    }

    pub fn submit_new_memory(&mut self) {
        let content = self.memories.new_content.text.trim().to_owned();
        if content.is_empty() || self.memories.submitting {
            return;
        }
        if self.memories.new_scope == MemoryScope::Project
            && self.memories.new_project_id.is_empty()
        {
            return;
        }
        self.memories.submitting = true;
        self.memories.memories_error = None;
        let input = CreateMemoryInput {
            scope: Some(self.memories.new_scope),
            project_id: (self.memories.new_scope == MemoryScope::Project)
                .then(|| self.memories.new_project_id.clone()),
            kind: Some(self.memories.new_kind),
            content,
        };
        self.preferences
            .send_global(Command::CreateMemory { input });
    }

    pub fn on_memories_search_change(&mut self) {
        let next = self.memories.search_edit.text.clone();
        if next == self.memories.filter.q {
            return;
        }
        self.memories.filter.q = next;
        self.memories.memories_rev = self.memories.memories_rev.wrapping_add(1);
        self.load_memories();
    }

    pub fn toggle_memories_dropdown(&mut self, which: MemoriesDropdown) {
        self.memories.model_picker.open = false;
        self.memories.open_dropdown = if self.memories.open_dropdown == Some(which) {
            None
        } else {
            Some(which)
        };
    }

    pub fn toggle_memory_group_collapsed(&mut self, key: String) {
        if !self.memories.collapsed_groups.remove(&key) {
            self.memories.collapsed_groups.insert(key);
        }
        self.memories.memories_rev = self.memories.memories_rev.wrapping_add(1);
    }

    pub fn toggle_memory_group_expanded(&mut self, key: String) {
        if !self.memories.expanded_groups.remove(&key) {
            self.memories.expanded_groups.insert(key);
        }
        self.memories.memories_rev = self.memories.memories_rev.wrapping_add(1);
    }

    pub fn start_edit_memory(&mut self, id: String, content: String) {
        self.memories.confirm_delete_id = None;
        self.memories.deleting_id = None;
        self.memories.saving_edit_id = None;
        self.memories.editing_id = Some(id);
        self.memories.edit_content = TextEdit::new(content);
        self.memories.memories_rev = self.memories.memories_rev.wrapping_add(1);
    }

    pub fn cancel_edit_memory(&mut self) {
        self.memories.editing_id = None;
        self.memories.saving_edit_id = None;
        self.memories.memories_rev = self.memories.memories_rev.wrapping_add(1);
    }

    pub fn save_edit_memory(&mut self, id: String) {
        let content = self.memories.edit_content.text.trim().to_owned();
        if content.is_empty() || self.memories.busy_ids.contains(&id) {
            return;
        }
        self.memories.busy_ids.insert(id.clone());
        self.memories.saving_edit_id = Some(id.clone());
        self.memories.memories_rev = self.memories.memories_rev.wrapping_add(1);
        self.preferences.send_global(Command::UpdateMemory {
            id,
            patch: UpdateMemoryInput {
                content: Some(content),
                kind: None,
                status: None,
            },
        });
    }

    pub fn toggle_pin_memory(&mut self, id: String, current_status: MemoryStatus) {
        if self.memories.busy_ids.contains(&id) {
            return;
        }
        let next = if current_status == MemoryStatus::Pinned {
            MemoryStatus::Active
        } else {
            MemoryStatus::Pinned
        };
        self.memories.busy_ids.insert(id.clone());
        self.memories.memories_rev = self.memories.memories_rev.wrapping_add(1);
        self.preferences.send_global(Command::UpdateMemory {
            id,
            patch: UpdateMemoryInput {
                content: None,
                kind: None,
                status: Some(next),
            },
        });
    }

    pub fn reject_memory(&mut self, id: String) {
        if self.memories.busy_ids.contains(&id) {
            return;
        }
        self.memories.busy_ids.insert(id.clone());
        self.memories.memories_rev = self.memories.memories_rev.wrapping_add(1);
        self.preferences.send_global(Command::UpdateMemory {
            id,
            patch: UpdateMemoryInput {
                content: None,
                kind: None,
                status: Some(MemoryStatus::Rejected),
            },
        });
    }

    pub fn ask_delete_memory(&mut self, id: String) {
        self.memories.editing_id = None;
        self.memories.saving_edit_id = None;
        self.memories.deleting_id = None;
        self.memories.confirm_delete_id = Some(id);
        self.memories.memories_rev = self.memories.memories_rev.wrapping_add(1);
    }

    pub fn cancel_delete_memory(&mut self) {
        self.memories.confirm_delete_id = None;
        self.memories.deleting_id = None;
        self.memories.memories_rev = self.memories.memories_rev.wrapping_add(1);
    }

    pub fn confirm_delete_memory(&mut self, id: String) {
        if self.memories.busy_ids.contains(&id) {
            return;
        }
        self.memories.busy_ids.insert(id.clone());
        self.memories.deleting_id = Some(id.clone());
        self.memories.memories_rev = self.memories.memories_rev.wrapping_add(1);
        self.preferences.send_global(Command::DeleteMemory { id });
    }

    fn apply_loaded_reflection_settings(&mut self, settings: ReflectionSettings) {
        self.memories.run_at_edit = TextEdit::new(settings.run_at.clone());
        self.memories.min_idle_edit = TextEdit::new(settings.min_idle_minutes.to_string());
        self.memories.max_sessions_edit = TextEdit::new(settings.max_sessions_per_run.to_string());
        self.memories.saved = settings.clone();
        self.memories.draft = settings;
        self.memories.reflection_loaded = true;
    }

    pub(in crate::ui) fn apply_memories_reply(&mut self, reply: Reply) {
        match reply {
            Reply::MemoryReflectionLoaded { settings, runs } => {
                self.memories.reflection_loading = false;
                match (settings, runs) {
                    (Ok(s), Ok(r)) => {
                        self.apply_loaded_reflection_settings(s);
                        self.memories.running = has_running_reflection(&r);
                        self.memories.runs = r;
                        self.memories.reflection_error = None;
                    }
                    (Err(err), _) | (_, Err(err)) => {
                        self.memories.reflection_error = Some(err.message);
                    }
                }
            }
            Reply::MemoryRunsLoaded(Ok(runs)) => {
                self.memories.running = has_running_reflection(&runs);
                self.memories.runs = runs;
            }
            Reply::MemoryRunsLoaded(Err(_)) => {}
            Reply::MemorySettingsSaved(result) => {
                self.memories.saving = false;
                match result {
                    Ok(settings) => {
                        self.apply_loaded_reflection_settings(settings);
                        self.memories.reflection_error = None;
                        self.show_toast("Memory settings saved", ToastTone::Info);
                    }
                    Err(err) => {
                        self.memories.reflection_error = Some(err.message);
                    }
                }
            }
            Reply::MemoryReflectionTriggered(result) => match result {
                Ok(started) => {
                    self.memories.running = true;
                    self.memories.reflection_error = None;
                    let msg = if started {
                        "Started memory reflection"
                    } else {
                        "Reflection run already in progress"
                    };
                    self.show_toast(msg, ToastTone::Info);
                    self.preferences.send_global(Command::LoadMemoryRuns {
                        limit: crate::model::settings::memory::RUNS_FETCH_LIMIT,
                    });
                }
                Err(err) => {
                    self.memories.reflection_error = Some(err.message);
                }
            },
            Reply::MemoriesLoaded(result) => {
                self.memories.memories_loading = false;
                match result {
                    Ok(items) => {
                        self.memories.memories = items;
                        self.memories.memories_loaded = true;
                        self.memories.memories_error = None;
                        self.memories.memories_rev = self.memories.memories_rev.wrapping_add(1);
                    }
                    Err(err) => {
                        self.memories.memories_error = Some(err.message);
                    }
                }
            }
            Reply::MemoryCreated(result) => {
                // Only close the add-memory form if it is still waiting on this save.
                let waiting = std::mem::take(&mut self.memories.submitting);
                match result {
                    Ok(_) => {
                        if waiting {
                            self.memories.new_content = TextEdit::default();
                            self.memories.adding = false;
                        }
                        self.memories.memories_error = None;
                        self.load_memories();
                    }
                    Err(err) => {
                        if waiting {
                            self.memories.memories_error = Some(err.message);
                        } else {
                            self.show_toast(
                                format!("Could not save memory: {}", err.message),
                                ToastTone::Error,
                            );
                        }
                    }
                }
            }
            Reply::MemoryUpdated { id, result } => {
                self.memories.busy_ids.remove(&id);
                let waiting_edit = self.memories.saving_edit_id.as_deref() == Some(id.as_str())
                    && self.memories.editing_id.as_deref() == Some(id.as_str());
                if self.memories.saving_edit_id.as_deref() == Some(id.as_str()) {
                    self.memories.saving_edit_id = None;
                }
                match result {
                    Ok(updated) => {
                        if updated.status == MemoryStatus::Rejected
                            && !self.memories.filter.status.includes_rejected()
                        {
                            self.memories.memories.retain(|m| m.id != id);
                        } else if let Some(slot) =
                            self.memories.memories.iter_mut().find(|m| m.id == id)
                        {
                            *slot = updated;
                        }
                        if waiting_edit {
                            self.memories.editing_id = None;
                        }
                        self.memories.memories_error = None;
                        self.memories.memories_rev = self.memories.memories_rev.wrapping_add(1);
                    }
                    Err(err) => {
                        if waiting_edit {
                            self.memories.memories_error = Some(err.message);
                        } else {
                            self.show_toast(
                                format!("Could not update memory: {}", err.message),
                                ToastTone::Error,
                            );
                        }
                        self.memories.memories_rev = self.memories.memories_rev.wrapping_add(1);
                    }
                }
            }
            Reply::MemoryDeleted { id, result } => {
                self.memories.busy_ids.remove(&id);
                let waiting_delete = self.memories.deleting_id.as_deref() == Some(id.as_str())
                    && self.memories.confirm_delete_id.as_deref() == Some(id.as_str());
                if self.memories.deleting_id.as_deref() == Some(id.as_str()) {
                    self.memories.deleting_id = None;
                }
                match result {
                    Ok(()) => {
                        self.memories.memories.retain(|m| m.id != id);
                        if waiting_delete {
                            self.memories.confirm_delete_id = None;
                        }
                        self.memories.memories_error = None;
                        self.memories.memories_rev = self.memories.memories_rev.wrapping_add(1);
                    }
                    Err(err) => {
                        if waiting_delete {
                            self.memories.memories_error = Some(err.message);
                        } else {
                            self.show_toast(
                                format!("Could not delete memory: {}", err.message),
                                ToastTone::Error,
                            );
                        }
                        self.memories.memories_rev = self.memories.memories_rev.wrapping_add(1);
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn set_new_memory_kind(&mut self, kind: MemoryKind) {
        self.memories.new_kind = kind;
        self.memories.open_dropdown = None;
    }

    pub(super) fn set_new_memory_scope(&mut self, scope: MemoryScope) {
        self.memories.new_scope = scope;
        self.memories.open_dropdown = None;
        if scope == MemoryScope::Project
            && self.memories.new_project_id.is_empty()
            && let Some(first) = self.sidebar.store.projects.first()
        {
            self.memories.new_project_id = first.id.clone();
        }
    }

    pub(super) fn set_new_memory_project(&mut self, project_id: String) {
        self.memories.new_project_id = project_id;
        self.memories.open_dropdown = None;
    }

    pub(super) fn set_filter_scope(&mut self, scope: Option<MemoryScope>) {
        self.memories.filter.scope = scope;
        self.memories.filter.project_id.clear();
        self.memories.open_dropdown = None;
        self.load_memories();
    }

    pub(super) fn set_filter_project(&mut self, project_id: String) {
        self.memories.filter.project_id = project_id;
        self.memories.open_dropdown = None;
        self.load_memories();
    }

    pub(super) fn set_filter_kind(&mut self, kind: Option<MemoryKind>) {
        self.memories.filter.kind = kind;
        self.memories.open_dropdown = None;
        self.load_memories();
    }

    pub(super) fn set_filter_status(
        &mut self,
        status: crate::model::settings::memory::MemoryStatusFilter,
    ) {
        self.memories.filter.status = status;
        self.memories.open_dropdown = None;
        self.load_memories();
    }
}

/// Keeps `MemoryRecord` unused warning away if needed in tests.
#[allow(dead_code)]
fn _touch(_: &MemoryRecord) {}
