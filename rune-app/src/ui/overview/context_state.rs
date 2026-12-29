//! Isolated per-bot state for the Bot Context modal and the overview's update card.

use std::collections::{HashMap, HashSet};

use rune::TextEdit;

use crate::model::context::{
    BotContext, BotContextChange, BotContextItem, BotContextProgress, ContextCommand, ContextReply,
    NewContextItem, PatchContextItem, UNDO_CONFLICT, progress_fraction,
};
use crate::model::overview::api::{Data, Want};
use crate::ui::State;

/// How long "Bot Context updated" stays visible after finishing (matches `DONE_MS`).
pub const DONE_SECS: f64 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ContextTab {
    #[default]
    Items,
    Rendered,
    History,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum UpdatePhase {
    #[default]
    Hidden,
    Running,
    Done,
    Failed,
}

/// Overview card tracking state for one bot's running/completed/failed context update.
#[derive(Clone, Debug, Default)]
pub struct UpdateCardState {
    pub bot_id: String,
    pub phase: UpdatePhase,
    pub was_updating: bool,
    pub furthest: f32,
    pub progress: Option<BotContextProgress>,
    pub error: Option<String>,
    pub hide_at: Option<f64>,
}

impl UpdateCardState {
    pub fn sync_for_bot(&mut self, bot_id: &str, ctx: Option<&BotContext>, clock: f64) {
        if self.bot_id != bot_id {
            self.bot_id = bot_id.to_owned();
            self.was_updating = ctx.is_some_and(|c| c.updating);
            self.phase = if self.was_updating {
                UpdatePhase::Running
            } else {
                UpdatePhase::Hidden
            };
            self.furthest = ctx
                .and_then(|c| c.progress.as_ref())
                .map_or(0.0, |p| progress_fraction(Some(p)));
            self.progress = ctx.and_then(|c| c.progress.clone());
            self.error = ctx.and_then(|c| c.last_error.clone());
            self.hide_at = None;
            return;
        }
        let Some(ctx) = ctx else {
            return;
        };
        let updating = ctx.updating;
        if let Some(p) = &ctx.progress {
            self.progress = Some(p.clone());
        }
        if updating != self.was_updating {
            self.was_updating = updating;
            if updating {
                self.furthest = 0.0;
                self.progress = ctx.progress.clone();
                self.phase = UpdatePhase::Running;
                self.hide_at = None;
                self.error = None;
            } else if let Some(err) = &ctx.last_error {
                self.phase = UpdatePhase::Failed;
                self.error = Some(err.clone());
                self.hide_at = None;
            } else {
                self.phase = UpdatePhase::Done;
                self.error = None;
                self.hide_at = Some(clock + DONE_SECS);
            }
        }
        let frac = progress_fraction(self.progress.as_ref());
        if frac > self.furthest {
            self.furthest = frac;
        }
    }

    pub fn dismiss(&mut self) {
        self.phase = UpdatePhase::Hidden;
        self.hide_at = None;
    }

    pub fn tick(&mut self, clock: f64) -> bool {
        if self.phase == UpdatePhase::Done
            && let Some(due) = self.hide_at
            && clock >= due
        {
            self.phase = UpdatePhase::Hidden;
            self.hide_at = None;
            return true;
        }
        false
    }
}

/// An unsaved add or edit draft. Lives above the tabs so background refreshes never drop it.
pub struct ItemDraft {
    pub base: Option<BotContextItem>,
    pub section: String,
    pub text: TextEdit,
    pub pinned: bool,
}

impl ItemDraft {
    pub fn is_dirty(&self) -> bool {
        match &self.base {
            None => !self.text.text.trim().is_empty(),
            Some(base) => self.text.text != base.text || self.section != base.section,
        }
    }
}

/// Change log state owned by one open modal session.
#[derive(Default)]
pub struct HistoryState {
    pub changes: Option<Vec<BotContextChange>>,
    /// `Some(Some(cursor))` has more pages, `Some(None)` at the end, `None` unpaged.
    pub cursor: Option<Option<String>>,
    pub error: Option<String>,
    pub older_error: Option<String>,
    pub loading_older: bool,
    pub open_ids: HashSet<String>,
    pub busy_id: Option<String>,
    pub undo_error: Option<(String, String)>,
}

/// Everything belonging to one open Bot Context window. Created fresh on open, dropped on close.
pub struct BotContextSession {
    pub generation: u64,
    pub bot_id: String,
    pub bot_name: String,
    pub tab: ContextTab,
    pub data: Option<BotContext>,
    pub error: Option<String>,
    pub draft: Option<ItemDraft>,
    pub saving: bool,
    pub saving_draft: bool,
    pub save_error: Option<String>,
    pub action_error: Option<String>,
    pub starting: bool,
    pub discarding: bool,
    pub open_items: HashSet<String>,
    pub confirming_delete: Option<String>,
    pub collapsed_open: HashSet<&'static str>,
    pub collapsed_shown: HashMap<&'static str, usize>,
    pub history: HistoryState,
}

impl BotContextSession {
    pub fn new(
        generation: u64,
        bot_id: String,
        bot_name: String,
        seed: Option<BotContext>,
    ) -> Self {
        Self {
            generation,
            bot_id,
            bot_name,
            tab: ContextTab::Items,
            data: seed,
            error: None,
            draft: None,
            saving: false,
            saving_draft: false,
            save_error: None,
            action_error: None,
            starting: false,
            discarding: false,
            open_items: HashSet::new(),
            confirming_delete: None,
            collapsed_open: HashSet::new(),
            collapsed_shown: HashMap::new(),
            history: HistoryState::default(),
        }
    }

    pub fn try_close(&mut self) -> bool {
        if self.draft.as_ref().is_some_and(ItemDraft::is_dirty) {
            self.discarding = true;
            false
        } else {
            true
        }
    }
}

impl State {
    pub fn open_bot_context(&mut self, bot_id: &str) {
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id) else {
            return;
        };
        let seed = self.overview.store.context(bot_id).data.cloned();
        let generation = self.overview.next_context_gen();
        self.overview.context_session = Some(BotContextSession::new(
            generation,
            bot.id.clone(),
            bot.name.clone(),
            seed,
        ));
        self.overview.send_context(
            generation,
            ContextCommand::FetchContext {
                bot_id: bot_id.to_owned(),
            },
        );
    }

    pub fn request_close_bot_context(&mut self) {
        let close = self
            .overview
            .context_session
            .as_mut()
            .is_some_and(BotContextSession::try_close);
        if close {
            self.overview.context_session = None;
        }
    }

    pub fn force_close_bot_context(&mut self) {
        self.overview.context_session = None;
    }

    pub fn refresh_bot_context(&mut self) {
        let Some(ses) = &self.overview.context_session else {
            return;
        };
        let (generation, bot_id) = (ses.generation, ses.bot_id.clone());
        self.overview
            .send_context(generation, ContextCommand::FetchContext { bot_id });
    }

    pub fn update_bot_context_now(&mut self) {
        let Some(ses) = self.overview.context_session.as_mut() else {
            return;
        };
        if ses.starting {
            return;
        }
        ses.starting = true;
        ses.action_error = None;
        let (generation, bot_id) = (ses.generation, ses.bot_id.clone());
        self.overview
            .send_context(generation, ContextCommand::UpdateContext { bot_id });
    }

    pub fn save_context_draft(&mut self) {
        let Some(ses) = self.overview.context_session.as_mut() else {
            return;
        };
        if ses.saving {
            return;
        }
        let Some(draft) = &ses.draft else {
            return;
        };
        let trimmed = draft.text.text.trim().to_owned();
        if trimmed.is_empty() {
            return;
        }
        let (generation, bot_id) = (ses.generation, ses.bot_id.clone());
        let cmd = if let Some(base) = &draft.base {
            let mut patch = PatchContextItem::default();
            if trimmed != base.text {
                patch.text = Some(trimmed);
            }
            if draft.section != base.section {
                patch.section = Some(draft.section.clone());
            }
            if patch.is_empty() {
                ses.draft = None;
                ses.save_error = None;
                ses.discarding = false;
                return;
            }
            ContextCommand::PatchItem {
                bot_id,
                item_id: base.id.clone(),
                patch,
            }
        } else {
            ContextCommand::AddItem {
                bot_id,
                item: NewContextItem {
                    section: draft.section.clone(),
                    text: trimmed,
                    pinned: Some(draft.pinned),
                },
            }
        };
        ses.saving = true;
        ses.saving_draft = true;
        ses.save_error = None;
        ses.action_error = None;
        self.overview.send_context(generation, cmd);
    }

    pub fn patch_context_item(&mut self, item_id: String, patch: PatchContextItem) {
        let Some(ses) = self.overview.context_session.as_mut() else {
            return;
        };
        if ses.saving {
            return;
        }
        ses.saving = true;
        ses.saving_draft = false;
        ses.action_error = None;
        let (generation, bot_id) = (ses.generation, ses.bot_id.clone());
        self.overview.send_context(
            generation,
            ContextCommand::PatchItem {
                bot_id,
                item_id,
                patch,
            },
        );
    }

    pub fn delete_context_item(&mut self, item_id: String) {
        let Some(ses) = self.overview.context_session.as_mut() else {
            return;
        };
        if ses.saving {
            return;
        }
        ses.saving = true;
        ses.saving_draft = false;
        ses.action_error = None;
        let (generation, bot_id) = (ses.generation, ses.bot_id.clone());
        self.overview
            .send_context(generation, ContextCommand::DeleteItem { bot_id, item_id });
    }

    pub fn load_context_history(&mut self, append: bool) {
        let Some(ses) = self.overview.context_session.as_mut() else {
            return;
        };
        let (generation, bot_id) = (ses.generation, ses.bot_id.clone());
        let before = if append {
            match &ses.history.cursor {
                Some(Some(c)) if !ses.history.loading_older => {
                    ses.history.loading_older = true;
                    ses.history.older_error = None;
                    Some(c.clone())
                }
                _ => return,
            }
        } else {
            None
        };
        self.overview.send_context(
            generation,
            ContextCommand::ListChanges {
                bot_id,
                limit: crate::model::context::HISTORY_PAGE,
                before,
                append,
            },
        );
    }

    pub fn undo_context_change(&mut self, change_id: String) {
        let Some(ses) = self.overview.context_session.as_mut() else {
            return;
        };
        if ses.history.busy_id.is_some() {
            return;
        }
        ses.history.busy_id = Some(change_id.clone());
        ses.history.undo_error = None;
        let (generation, bot_id) = (ses.generation, ses.bot_id.clone());
        self.overview
            .send_context(generation, ContextCommand::UndoChange { bot_id, change_id });
    }

    pub fn apply_context_reply(&mut self, generation: u64, reply: ContextReply) {
        if matches!(reply, ContextReply::CompactionLive { .. }) {
            self.apply_compaction_live_reply(generation, reply);
            return;
        }
        let Some(ses) = self.overview.context_session.as_mut() else {
            return;
        };
        if ses.generation != generation {
            return;
        }
        let mut should_refresh = false;
        let mut should_reload_history = false;
        let mut store_update: Option<(String, BotContext)> = None;

        match reply {
            ContextReply::ContextFetched { bot_id, result } if bot_id == ses.bot_id => match result
            {
                Ok(ctx) => {
                    store_update = Some((bot_id, ctx.clone()));
                    ses.data = Some(ctx);
                    ses.error = None;
                }
                Err(err) => {
                    ses.error = Some(err.message);
                }
            },
            ContextReply::UpdateStarted { bot_id, result } if bot_id == ses.bot_id => {
                ses.starting = false;
                match result {
                    Ok(()) => {
                        if let Some(d) = ses.data.as_mut() {
                            d.updating = true;
                        }
                        self.overview
                            .update_card
                            .sync_for_bot(&bot_id, ses.data.as_ref(), 0.0);
                        should_refresh = true;
                    }
                    Err(err) => {
                        let queued = self
                            .overview
                            .update_card
                            .progress
                            .as_ref()
                            .is_some_and(|p| p.queued);
                        if !(err.status == 409 && queued) {
                            ses.action_error = Some(if err.status == 409 {
                                "An update is already running, or Bot Context is off.".to_owned()
                            } else {
                                err.message
                            });
                        }
                        should_refresh = true;
                    }
                }
            }
            ContextReply::ItemSaved { bot_id, result } if bot_id == ses.bot_id => {
                ses.saving = false;
                ses.saving_draft = false;
                match result {
                    Ok(_) => {
                        ses.draft = None;
                        ses.save_error = None;
                        ses.discarding = false;
                        should_refresh = true;
                        should_reload_history = ses.tab == ContextTab::History;
                    }
                    Err(err) => {
                        ses.save_error = Some(err.message);
                    }
                }
            }
            ContextReply::ItemPatched { bot_id, result } if bot_id == ses.bot_id => {
                ses.saving = false;
                let own = std::mem::take(&mut ses.saving_draft);
                match result {
                    Ok(_) => {
                        if own {
                            ses.draft = None;
                            ses.save_error = None;
                            ses.discarding = false;
                        }
                        should_refresh = true;
                        should_reload_history = ses.tab == ContextTab::History;
                    }
                    Err(err) => {
                        if own {
                            ses.save_error = Some(err.message);
                        } else {
                            ses.action_error = Some(err.message);
                        }
                    }
                }
            }
            ContextReply::ItemDeleted { bot_id, result } if bot_id == ses.bot_id => {
                ses.saving = false;
                ses.saving_draft = false;
                ses.confirming_delete = None;
                match result {
                    Ok(()) => {
                        should_refresh = true;
                        should_reload_history = ses.tab == ContextTab::History;
                    }
                    Err(err) => {
                        ses.action_error = Some(err.message);
                    }
                }
            }
            ContextReply::ChangesListed {
                bot_id,
                append,
                result,
            } if bot_id == ses.bot_id => match result {
                Ok(page) => {
                    ses.history.loading_older = false;
                    let next_cursor = if page.paged {
                        Some(page.next_cursor)
                    } else {
                        None
                    };
                    if append {
                        let existing = ses.history.changes.get_or_insert_with(Vec::new);
                        let seen: HashSet<String> = existing.iter().map(|c| c.id.clone()).collect();
                        for ch in page.changes {
                            if !seen.contains(&ch.id) {
                                existing.push(ch);
                            }
                        }
                        ses.history.cursor = next_cursor;
                        ses.history.older_error = None;
                    } else {
                        ses.history.changes = Some(page.changes);
                        ses.history.cursor = next_cursor;
                        ses.history.error = None;
                    }
                }
                Err(err) => {
                    ses.history.loading_older = false;
                    if append {
                        ses.history.older_error = Some(err.message);
                    } else {
                        ses.history.error = Some(err.message);
                    }
                }
            },
            ContextReply::ChangeUndone {
                bot_id,
                change_id,
                result,
            } if bot_id == ses.bot_id => {
                ses.history.busy_id = None;
                match result {
                    Ok(()) => {
                        should_refresh = true;
                        should_reload_history = true;
                    }
                    Err(err) => {
                        let msg = if err.status == 409 {
                            UNDO_CONFLICT.to_owned()
                        } else {
                            err.message
                        };
                        ses.history.undo_error = Some((change_id, msg));
                        should_reload_history = true;
                    }
                }
            }
            _ => {}
        }

        if let Some((bot_id, ctx)) = store_update {
            self.overview
                .store
                .apply(&Want::Context(bot_id), Ok(Data::Context(ctx)));
        }
        if should_refresh {
            self.refresh_bot_context();
        }
        if should_reload_history {
            self.load_context_history(false);
        }
    }
}
