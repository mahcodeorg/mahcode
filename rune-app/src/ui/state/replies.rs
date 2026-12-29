//! Reply handling and shared UI-state/compaction hydration for [`State`].

use super::{Reply, State};
use crate::model::picker;
use crate::model::sidebar::order::sort_by_order;
use crate::model::sidebar::types::UiState;
use crate::model::transcript::Transcript;
use crate::model::types::Page;
use crate::ui::kit;

impl State {
    /// Applies a `UiState` document if its revision is at least as new as ours (or strictly newer
    /// when `require_newer` is set, to ignore our own echo).
    pub(in crate::ui) fn apply_ui_state_doc(&mut self, doc: UiState, require_newer: bool) -> bool {
        if require_newer && doc.revision <= self.ui_state_revision {
            return false;
        }
        if !require_newer && doc.revision < self.ui_state_revision {
            return false;
        }
        self.ui_state_revision = doc.revision;
        self.bot_order = doc.bot_order.clone();
        self.sidebar.store.ui_state = doc;
        self.sidebar.store.ui_state_loaded = true;
        self.sidebar.store.ui_state_error = None;
        self.app_settings.confirmed_sidebar_prefs =
            Some(self.sidebar.store.ui_state.prefs.sidebar.clone());
        self.sidebar.seed_collapsed();
        self.sort_bots();
        true
    }

    /// Puts the bots in the daemon's order, then the person's (with pending moves replayed).
    pub(in crate::ui) fn sort_bots(&mut self) {
        self.bots
            .sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
        let order = self.displayed_bot_order();
        self.bots = sort_by_order(&self.bots, &order, |b| b.id.as_str());
    }

    /// Whether any visible elapsed clock needs the shared 1-second timer right now.
    pub fn has_running_clock(&self) -> bool {
        if let crate::model::auth::AuthState::Throttled { until_ms } = self.auth
            && until_ms > crate::model::auth::now_ms()
        {
            return true;
        }
        if let Some(bot) = self.bot() {
            if bot.compacting || bot.summarizing || bot.running() {
                return true;
            }
            if self
                .chats
                .get(&bot.session_id)
                .is_some_and(|c| !c.background_processes.is_empty())
            {
                return true;
            }
        }
        if self
            .pairing_seconds_left(crate::model::auth::now_ms())
            .is_some()
        {
            return true;
        }
        self.overview
            .compaction_live
            .as_ref()
            .is_some_and(|ses| ses.live.as_ref().is_some_and(|l| l.active))
    }

    /// Merges compaction/migration elapsed start time, stage, and words from `GET /api/bots`:
    /// never fewer words, never an earlier stage, and keeps the known start time unless it
    /// differs by more than 2 seconds.
    pub(super) fn hydrate_summary_progress(&mut self) {
        let now_ms = chrono::Utc::now().timestamp_millis();
        for bot in &self.bots {
            if !bot.compacting && !bot.summarizing {
                continue;
            }
            if let Some(snap) = &bot.summary_progress {
                let chat = self.chats.entry(bot.session_id.clone()).or_default();
                chat.summary_progress.merge_snapshot(snap);
                chat.summary_words = chat.summary_progress.words;
                let elapsed_ms = if bot.compacting {
                    snap.compaction_ms
                } else {
                    snap.migration_ms
                };
                if let Some(ms) = elapsed_ms {
                    let candidate = now_ms - ms.max(0);
                    match chat.summary_started_at_ms {
                        Some(existing) if (existing - candidate).abs() <= 2_000 => {}
                        _ => chat.summary_started_at_ms = Some(candidate),
                    }
                }
            }
        }
    }

    pub fn apply(&mut self, reply: Reply) {
        match reply {
            Reply::Bots(Ok(bots)) => {
                self.bots = bots;
                self.hydrate_summary_progress();
                self.sort_bots();
                self.forget_gone_bot_menu();
                self.bots_loaded = true;
                self.bots_error = None;
                self.preferences.sync_from_bots(&self.bots);
                if let Some(id) = self.reopen.take()
                    && self.selected.is_none()
                {
                    self.select(&id);
                }
                self.settle_running();
                self.send_queued();
            }
            Reply::Bots(Err(error)) => self.bots_error = Some(error),
            Reply::Health(Ok(health)) => self.health = health,
            Reply::Health(Err(_)) => {}
            Reply::UtilityModels(Ok(models)) => {
                self.app_settings.utility_models = Some(models);
                self.app_settings.utility_loaded = true;
                if matches!(
                    self.app_settings.utility_error,
                    Some((crate::ui::app_settings::UtilityArea::Load, _))
                ) {
                    self.app_settings.utility_error = None;
                }
            }
            Reply::UtilityModels(Err(err)) => {
                let msg = if err.is_empty() {
                    "Could not load the utility models.".to_owned()
                } else {
                    err
                };
                self.app_settings.utility_error =
                    Some((crate::ui::app_settings::UtilityArea::Load, msg));
            }
            Reply::UtilityModelsSaved { area, result } => {
                self.app_settings.utility_saving = false;
                match result {
                    Ok(models) => {
                        self.app_settings.utility_models = Some(models);
                        self.app_settings.utility_loaded = true;
                        self.app_settings.utility_status = Some(area);
                        self.app_settings.utility_error = None;
                    }
                    Err(err) => {
                        let msg = if err.is_empty() {
                            "Could not save.".to_owned()
                        } else {
                            err
                        };
                        self.app_settings.utility_error = Some((area, msg));
                    }
                }
            }
            Reply::UtilityConcurrency(Ok(limit)) => {
                self.app_settings.utility_concurrency = limit;
            }
            Reply::UtilityConcurrency(Err(_)) => {}
            Reply::ModelStats(Ok(stats)) => {
                self.app_settings.model_stats.loaded = true;
                self.app_settings.model_stats.error = None;
                self.app_settings.model_stats.data = Some(stats.clone());
                self.model_stats = Some(stats);
                self.rebuild_model_stats_matched();
            }
            Reply::ModelStats(Err(err)) => {
                self.app_settings.model_stats.loaded = true;
                self.app_settings.model_stats.error = Some(if err.is_empty() {
                    "Could not load model stats.".to_owned()
                } else {
                    err
                });
            }
            Reply::ModelStatsSaved(result) => {
                self.app_settings.model_stats.saving = false;
                match result {
                    Ok(stats) => {
                        self.app_settings.model_stats.loaded = true;
                        self.app_settings.model_stats.error = None;
                        self.app_settings.model_stats.key_input =
                            rune::TextEdit::default().secure();
                        self.app_settings.model_stats.data = Some(stats.clone());
                        self.model_stats = Some(stats);
                        self.rebuild_model_stats_matched();
                    }
                    Err(err) => {
                        self.app_settings.model_stats.error = Some(if err.is_empty() {
                            "Could not save model stats settings.".to_owned()
                        } else {
                            err
                        });
                    }
                }
            }
            Reply::ModelStatsRefreshed(result) => {
                self.app_settings.model_stats.refreshing = false;
                match result {
                    Ok(stats) => {
                        self.app_settings.model_stats.loaded = true;
                        self.app_settings.model_stats.error = None;
                        self.app_settings.model_stats.data = Some(stats.clone());
                        self.model_stats = Some(stats);
                        self.rebuild_model_stats_matched();
                    }
                    Err(err) => {
                        self.app_settings.model_stats.error = Some(if err.is_empty() {
                            "Could not refresh model stats.".to_owned()
                        } else {
                            err
                        });
                    }
                }
            }
            Reply::UtilityConcurrencySaved(result) => {
                self.app_settings.utility_saving = false;
                match result {
                    Ok(limit) => {
                        self.app_settings.utility_concurrency = Some(limit);
                        self.app_settings.utility_status =
                            Some(crate::ui::app_settings::UtilityArea::Limit);
                        self.app_settings.utility_error = None;
                    }
                    Err(err) => {
                        let msg = if err.is_empty() {
                            "Could not save the parallel call limit.".to_owned()
                        } else {
                            err
                        };
                        self.app_settings.utility_error =
                            Some((crate::ui::app_settings::UtilityArea::Limit, msg));
                    }
                }
            }
            Reply::BotOrder(order) => {
                if let Ok(doc) = order {
                    self.apply_ui_state_doc(doc, false);
                }
            }
            Reply::BotOrderSaved { batch_len, result } => {
                self.saving_order = false;
                match result {
                    Ok(saved) => {
                        self.apply_ui_state_doc(saved, false);
                        let drop_n = batch_len.min(self.pending_moves.len());
                        self.pending_moves.drain(..drop_n);
                        self.order_error = None;
                        self.sort_bots();
                        self.flush_bot_order();
                    }
                    Err(err) => {
                        self.pending_moves.clear();
                        self.sort_bots();
                        let reason = if err.is_empty() {
                            "unknown error"
                        } else {
                            err.as_str()
                        };
                        let msg = format!("Could not save the bot order: {reason}");
                        self.order_error = Some(msg.clone());
                        self.show_toast(msg, kit::ToastTone::Error);
                    }
                }
            }
            Reply::Permissions { model, result } => self.permissions_read(&model, result),
            Reply::BotForked { bot_id, result } => self.bot_forked(&bot_id, result.map(|b| *b)),
            Reply::Models(models) => {
                if let Ok(models) = models {
                    self.choices = picker::deduplicate(&models);
                    self.models = models;
                    self.rebuild_model_stats_matched();
                }
            }
            Reply::Favorites(list) => self.favorites = list.ok().or(self.favorites.take()),
            Reply::Engines(list) => {
                if let Ok(list) = list {
                    self.engines = list;
                }
            }
            Reply::FavoritesSet { previous, result } => self.favorites_saved(previous, result),
            Reply::ModelSet {
                session_id,
                previous,
                strategy,
                result,
            } => self.model_set(&session_id, previous, strategy, result),
            Reply::Preview {
                session_id,
                message_id,
                preview,
            } => self.previewed(&session_id, &message_id, preview),
            Reply::Branch { session_id, branch } => {
                if let (Some(chat), Ok(branch)) = (self.chats.get_mut(&session_id), branch) {
                    chat.branch = branch;
                }
            }
            Reply::Access {
                session_id,
                requests,
            } => {
                if let (Some(chat), Ok(requests)) = (self.chats.get_mut(&session_id), requests) {
                    chat.access = requests;
                    self.rebuild(&session_id);
                }
            }
            Reply::Processes {
                session_id,
                processes,
            } => {
                let refetch = if let Some(chat) = self.chats.get_mut(&session_id) {
                    chat.loading_processes = false;
                    if chat.processes_stale {
                        chat.processes_stale = false;
                        true
                    } else {
                        if let Ok(list) = processes {
                            for p in &list {
                                chat.record_process(
                                    p.tool_call_id.as_deref(),
                                    &p.status,
                                    p.exit_code,
                                );
                            }
                            chat.background_processes = list
                                .iter()
                                .filter(|p| p.status == "running")
                                .map(crate::model::activity::BackgroundProcess::from_wire)
                                .collect();
                        }
                        false
                    }
                } else {
                    false
                };
                if refetch {
                    self.load_processes(&session_id);
                }
            }
            Reply::Messages {
                session_id,
                before,
                page,
            } => self.page(session_id, before, page),
        }
    }

    fn page(&mut self, session_id: String, before: Option<String>, page: Result<Page, String>) {
        let running = self.running(&session_id);
        let own = self.bots.iter().any(|b| b.session_id == session_id);
        let Some(chat) = self.chats.get_mut(&session_id) else {
            return;
        };
        chat.loading = false;
        let stale = std::mem::take(&mut chat.stale);
        match page {
            // A failed re-read leaves what is shown; the offline note says why.
            Err(error) if before.is_none() && chat.loaded => {
                // A managed session can be gone while the daemon is fine.
                if own {
                    self.bots_error = Some(error);
                }
                return;
            }
            Err(error) => chat.error = Some(error),
            Ok(page) => {
                if before.is_some() {
                    chat.transcript.prepend_older(page);
                } else {
                    let had_live = !chat.transcript.messages.is_empty();
                    if chat.loaded || had_live {
                        for msg in &page.messages {
                            for call in &msg.tool_calls {
                                let changed = chat.transcript.messages.iter().any(|held| {
                                    held.tool_calls.iter().any(|hc| {
                                        hc.id == call.id
                                            && (hc.tool_name != call.tool_name
                                                || hc.arguments != call.arguments)
                                    })
                                });
                                if changed {
                                    self.diff_ui.note_args_changed(&call.id);
                                }
                            }
                        }
                        if !chat.loaded {
                            chat.transcript.has_more = page.has_more;
                        }
                        chat.transcript.refresh(page, running);
                    } else {
                        chat.transcript = Transcript::from_page(page);
                    }
                    chat.loaded = true;
                    if running {
                        chat.running_tools = crate::model::activity::running_tools_from_messages(
                            &chat.transcript.messages,
                            &chat.running_tools,
                        );
                    } else {
                        chat.running_tools.clear();
                        chat.activity_details_open_for.clear();
                    }
                }
                // Whatever the chat now holds was stored: it needs no confirmation.
                let stored = &chat.transcript;
                let before_len = self.outbox.items.len();
                self.outbox
                    .items
                    .retain(|m| m.session_id != session_id || !stored.contains(&m.id));
                if before_len != self.outbox.items.len() {
                    self.save();
                }
                self.rebuild(&session_id);
            }
        }
        if stale {
            self.reload(&session_id);
        }
    }

    pub(in crate::ui) fn rebuild_model_stats_matched(&mut self) {
        let Some(stats) = self.model_stats.as_ref().filter(|s| s.enabled) else {
            self.model_stats_matched = None;
            return;
        };
        let entries: Vec<kit::model_stats::ResolvedStat> = stats
            .models
            .iter()
            .map(|m| kit::model_stats::ResolvedStat {
                name: m.name.clone(),
                intelligence_index: m.intelligence_index,
                coding_index: m.coding_index,
                agentic_index: m.agentic_index,
                output_tokens_per_second: m.output_tokens_per_second,
                ttft_seconds: m.ttft_seconds,
                price_in: m.price_in,
                price_out: m.price_out,
                release_date: m.release_date.clone(),
            })
            .collect();
        let mut by_key = std::collections::BTreeMap::new();
        for model in &self.choices {
            let base = picker::base_id(&model.id);
            if let Some(idx) =
                crate::model::model_stats::match_model_stat_index(&model.id, None, &stats.models)
            {
                by_key.insert((base.to_owned(), None), idx);
            }
            for effort in picker::efforts(&self.models, &model.id) {
                if let Some(idx) = crate::model::model_stats::match_model_stat_index(
                    &model.id,
                    Some(effort),
                    &stats.models,
                ) {
                    by_key.insert((base.to_owned(), Some(effort)), idx);
                }
            }
        }
        self.model_stats_matched = Some(kit::model_stats::ResolvedStats {
            fetched_at: stats.fetched_at.clone(),
            entries,
            by_key,
        });
    }
}
