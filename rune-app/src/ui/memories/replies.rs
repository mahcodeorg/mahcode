//! Replies and daemon events for the Memories page.

use rune::TextEdit;

use super::super::kit::ToastTone;
use crate::model::settings::memory::{MemoryStatus, ReflectionSettings, has_running_reflection};
use crate::model::settings::types::{Command, Reply};
use crate::ui::{ActivePage, State};

impl State {
    /// The daemon started a reflection run.
    pub(in crate::ui) fn reflection_started(&mut self) {
        self.memories.running = true;
        if self.active_page == ActivePage::Memories {
            self.load_memory_runs();
        }
    }

    /// The daemon ended a reflection run: the button is live again, runs and memories are new.
    pub(in crate::ui) fn reflection_finished(&mut self) {
        self.memories.running = false;
        self.memories.triggering = false;
        if self.active_page == ActivePage::Memories {
            self.load_memory_runs();
            self.load_memories();
        }
    }

    fn load_memory_runs(&mut self) {
        self.preferences.send_global(Command::LoadMemoryRuns {
            limit: crate::model::settings::memory::RUNS_FETCH_LIMIT,
        });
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
                        if self.memories.reflection_loaded && self.reflection_dirty() {
                            // Unsaved edits stay; only the server's copy moves on.
                            self.memories.saved = s;
                        } else {
                            self.apply_loaded_reflection_settings(s);
                        }
                        self.memories.running = has_running_reflection(&r);
                        self.memories.runs = r;
                        self.memories.reflection_error = None;
                    }
                    (Ok(s), Err(err)) => {
                        // The settings are the server's: the form works, only the runs failed.
                        if self.memories.reflection_loaded && self.reflection_dirty() {
                            self.memories.saved = s;
                        } else {
                            self.apply_loaded_reflection_settings(s);
                        }
                        self.memories.reflection_error = Some(err.message);
                    }
                    (Err(err), _) => {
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
            Reply::MemoryReflectionTriggered(result) => {
                self.memories.triggering = false;
                match result {
                    Ok(started) => {
                        self.memories.running = true;
                        self.memories.reflection_error = None;
                        let msg = if started {
                            "Started memory reflection"
                        } else {
                            "Reflection run already in progress"
                        };
                        self.show_toast(msg, ToastTone::Info);
                        self.load_memory_runs();
                    }
                    Err(err) => {
                        self.memories.reflection_error = Some(err.message);
                    }
                }
            }
            Reply::MemoriesLoaded { seq, result } => {
                // A reply to an older request would show the wrong list.
                if seq != self.memories.list_seq {
                    return;
                }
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
                            self.memories.memories_error = None;
                        }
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
}
