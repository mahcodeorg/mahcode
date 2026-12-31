//! Compaction and summary progress live event handlers.

use super::super::state::State;
use super::After;
use crate::model::wire::Event;
use crate::ui::kit;
use crate::ui::overview;

impl State {
    pub(super) fn compaction_event(&mut self, event: Event, after: &mut After) {
        match event {
            Event::SessionSummaryProgress {
                session_id,
                delta,
                thinking,
                words,
            } => {
                let ev = Event::SessionSummaryProgress {
                    session_id: session_id.clone(),
                    delta: delta.clone(),
                    thinking,
                    words,
                };
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    chat.summary_progress.add_output(&delta, thinking, words);
                    if let Some(w) = words {
                        chat.summary_words = w;
                    } else {
                        chat.summary_words = chat.summary_progress.words;
                    }
                }
                self.forward_compaction_event(&ev);
            }
            Event::UtilityRetry {
                session_id,
                discard_preview,
                attempt,
                max_retries,
                retry_in_seconds,
                error,
            } => {
                let ev = Event::UtilityRetry {
                    session_id: session_id.clone(),
                    discard_preview,
                    attempt,
                    max_retries,
                    retry_in_seconds,
                    error: error.clone(),
                };
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    chat.summary_progress.queued = false;
                    chat.summary_progress.retry = Some(crate::model::compaction::ModelRetry {
                        attempt,
                        max_retries,
                        retry_in_seconds,
                        error,
                    });
                    if discard_preview {
                        chat.summary_progress.words = 0;
                        chat.summary_progress.writing = false;
                        chat.summary_progress.thinking = false;
                        chat.summary_words = 0;
                    }
                }
                self.forward_compaction_event(&ev);
            }
            Event::UtilityQueued {
                session_id,
                waiting,
            } => {
                let ev = Event::UtilityQueued {
                    session_id: session_id.clone(),
                    waiting,
                };
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    chat.summary_progress.queued = waiting;
                }
                self.forward_compaction_event(&ev);
            }
            Event::CompactionStarted { session_id } => {
                after.sessions = true;
                // A model switch compacts inside itself and keeps its own clock.
                let already_compacting = self
                    .bots
                    .iter()
                    .find(|b| b.session_id == session_id)
                    .is_some_and(|b| b.compacting || b.summarizing)
                    || self
                        .overview
                        .store
                        .session(&session_id)
                        .is_some_and(|s| s.summarizing);
                self.overview
                    .compaction_was_running
                    .insert(session_id.clone());
                self.overview.compaction_hide_at.remove(&session_id);
                if let Some(chat) = self.chats.get_mut(&session_id)
                    && (!already_compacting || chat.summary_started_at_ms.is_none())
                {
                    chat.summary_words = 0;
                    chat.summary_progress = crate::model::compaction::SummaryProgress::default();
                    chat.summary_started_at_ms = Some(chrono::Utc::now().timestamp_millis());
                }
                if let Some(bot) = self.bot_of(&session_id) {
                    bot.compacting = true;
                }
                if let Some(session) = self.overview.store.session_mut(&session_id) {
                    session.compacting = true;
                }
            }
            Event::CompactionCompleted {
                session_id,
                summary,
                tokens_after,
                compacted_message_count,
            } => {
                let ev = Event::CompactionCompleted {
                    session_id: session_id.clone(),
                    summary,
                    tokens_after,
                    compacted_message_count,
                };
                self.forward_compaction_event(&ev);
                after.sessions = true;
                let switching = self
                    .bots
                    .iter()
                    .any(|b| b.session_id == session_id && b.summarizing)
                    || self
                        .overview
                        .store
                        .session(&session_id)
                        .is_some_and(|s| s.summarizing);
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    let now_ms = chrono::Utc::now().timestamp_millis();
                    let stage = overview::compaction::to_kit_stage(chat.summary_progress.stage());
                    let elapsed_ms = chat.summary_started_at_ms.map(|ms| (now_ms - ms).max(0));
                    let detail = if stage == kit::CondenseStage::Writing {
                        kit::words_text(chat.summary_progress.words)
                            .unwrap_or_else(|| "Recent messages are kept as they are.".to_owned())
                    } else {
                        "Recent messages are kept as they are.".to_owned()
                    };
                    self.overview.compaction_last.insert(
                        session_id.clone(),
                        overview::compaction::LastCompaction {
                            stage,
                            since_ms: chat.summary_started_at_ms,
                            elapsed_ms,
                            note: None,
                            detail,
                        },
                    );
                    chat.summary_progress = crate::model::compaction::SummaryProgress::default();
                    if !switching {
                        chat.summary_started_at_ms = None;
                    }
                    chat.summary_words = 0;
                }
                if let Some(bot) = self.bot_of(&session_id) {
                    bot.compacting = false;
                    after.bots = true;
                }
                if let Some(session) = self.overview.store.session_mut(&session_id) {
                    session.compacting = false;
                }
                if self.chats.contains_key(&session_id) {
                    after.reload.insert(session_id.clone());
                }
                self.refresh_open_session_permission(&session_id);
            }
            _ => {}
        }
    }
}
