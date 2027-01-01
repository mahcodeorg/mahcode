//! State transitions and command/reply handling for the Memories page.

use rune::{TextEdit, Tx, WakeKey};

use super::{MemoriesDropdown, MemorySubTab};
use crate::model::overview::api::Want;
use crate::model::settings::draft::is_native_model;
use crate::model::settings::memory::{
    CreateMemoryInput, MEMORIES_FETCH_LIMIT, MemoryKind, MemoryScope, MemoryStatus,
    UpdateMemoryInput, build_memories_query, is_settings_dirty, run_now_disabled_reason,
};
use crate::model::settings::types::Command;
use crate::model::types::Model;
use crate::ui::{ActivePage, State};

/// Wake key for the debounced search request.
const SEARCH_WAKE: WakeKey = WakeKey::new(0x6d65_6d73_7263_u64);
/// How long typing must pause before a non-empty search is sent.
const SEARCH_DEBOUNCE_SECS: f64 = 0.2;
/// Bounds the web puts on the numeric reflection fields.
const MIN_IDLE_RANGE: std::ops::RangeInclusive<u32> = 5..=10_080;
const MAX_SESSIONS_RANGE: std::ops::RangeInclusive<u32> = 1..=500;

fn parse_in(text: &str, range: &std::ops::RangeInclusive<u32>) -> Option<u32> {
    text.trim()
        .parse::<u32>()
        .ok()
        .filter(|n| range.contains(n))
}

impl State {
    /// Opens the full-pane Memories page and loads reflection settings, runs, and memories.
    pub fn open_memories_page(&mut self) {
        self.reset_drawer();
        self.invalidate_combine_result();
        self.active_page = ActivePage::Memories;
        self.overview.sheet.close_now();
        self.telemetry.close();
        self.close_overlays();
        self.app_settings.open = false;
        self.overview.list_open = false;
        self.memories.open_dropdown = None;
        self.memories.model_picker.open = false;
        if self.memories.new_project_id.is_empty()
            && let Some(first) = self.sidebar.store.projects.first()
        {
            self.memories.new_project_id = first.id.clone();
        }
        // The reflection model picker lists the native models.
        self.request(Want::Models);
        self.load_memory_reflection();
        self.load_memories();
    }

    pub fn close_memories_page(&mut self) {
        self.active_page = ActivePage::Chat;
        self.memories.open_dropdown = None;
        self.memories.model_picker.open = false;
        self.count_session_in_front();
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

    /// Asks for the list; only the newest request's reply is applied.
    pub fn load_memories(&mut self) {
        self.memories.search_pending = false;
        self.memories.search_due = None;
        self.memories.list_seq = self.memories.list_seq.wrapping_add(1);
        self.memories.memories_loading = true;
        self.memories.memories_error = None;
        let query = build_memories_query(&self.memories.filter, MEMORIES_FETCH_LIMIT);
        self.preferences.send_global(Command::LoadMemories {
            seq: self.memories.list_seq,
            query,
        });
    }

    /// Sends the debounced search once typing paused; true when it did.
    pub(in crate::ui) fn poll_memories_search(&mut self, clock: f64, tx: &mut Tx) -> bool {
        if !self.memories.search_pending {
            return false;
        }
        let due = *self
            .memories
            .search_due
            .get_or_insert(clock + SEARCH_DEBOUNCE_SECS);
        if clock >= due {
            self.load_memories();
            return true;
        }
        tx.wake_at_key(SEARCH_WAKE, due);
        false
    }

    /// The settings form takes no edit, Save or Run until the server's settings are here: the
    /// draft would be the defaults, and saving them would overwrite the real ones.
    pub fn reflection_locked(&self) -> bool {
        self.memories.reflection_loading || !self.memories.reflection_loaded
    }

    pub fn set_reflection_enabled(&mut self, enabled: bool) {
        if self.reflection_locked() {
            return;
        }
        self.memories.draft.enabled = enabled;
    }

    pub fn set_reflection_expose_to_agents(&mut self, expose: bool) {
        if self.reflection_locked() {
            return;
        }
        self.memories.draft.expose_to_agents = expose;
    }

    pub fn set_reflection_model(&mut self, model: Option<String>) {
        self.memories.model_picker.open = false;
        if self.reflection_locked() {
            return;
        }
        self.memories.draft.model = model;
    }

    pub fn clear_reflection_model(&mut self) {
        if self.reflection_locked() {
            return;
        }
        self.memories.draft.model = None;
    }

    pub fn sync_reflection_text_fields(&mut self) {
        self.memories.draft.run_at = self.memories.run_at_edit.text.trim().to_owned();
        if let Some(n) = parse_in(&self.memories.min_idle_edit.text, &MIN_IDLE_RANGE) {
            self.memories.draft.min_idle_minutes = n;
        }
        if let Some(n) = parse_in(&self.memories.max_sessions_edit.text, &MAX_SESSIONS_RANGE) {
            self.memories.draft.max_sessions_per_run = n;
        }
    }

    /// "Min idle" holds something the daemon would refuse.
    pub fn min_idle_invalid(&self) -> bool {
        parse_in(&self.memories.min_idle_edit.text, &MIN_IDLE_RANGE).is_none()
    }

    /// "Max sessions" holds something the daemon would refuse.
    pub fn max_sessions_invalid(&self) -> bool {
        parse_in(&self.memories.max_sessions_edit.text, &MAX_SESSIONS_RANGE).is_none()
    }

    /// Unsaved edits: a changed setting, or a number that cannot be applied.
    pub fn reflection_dirty(&self) -> bool {
        is_settings_dirty(&self.memories.saved, &self.memories.draft)
            || self.min_idle_invalid()
            || self.max_sessions_invalid()
    }

    pub fn open_reflection_model_picker(&mut self, tx: &mut Tx) {
        if self.reflection_locked() {
            return;
        }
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
        if self.reflection_locked() {
            return;
        }
        self.sync_reflection_text_fields();
        if self.memories.saving
            || self.min_idle_invalid()
            || self.max_sessions_invalid()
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
        if self.reflection_locked()
            || self.memories.triggering
            || run_now_disabled_reason(
                &self.memories.draft,
                &self.memories.saved,
                self.memories.running,
            )
            .is_some()
        {
            return;
        }
        self.memories.triggering = true;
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
        if self.memories.filter.q.trim().is_empty() {
            self.load_memories();
        } else {
            // Typing goes on: wait for a pause before asking.
            self.memories.search_pending = true;
            self.memories.search_due = None;
        }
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
