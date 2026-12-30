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
        self.sync_layout_workspace();
        true
    }

    pub(in crate::ui) fn sync_layout_workspace(&mut self) {
        let anchor = self.sidebar.store.ui_state.active_workspace_id.as_deref();
        let active_sid = self.focused_session_id().map(str::to_owned);
        let active_ws = active_sid
            .as_deref()
            .and_then(|sid| self.overview.store.session(sid))
            .and_then(|s| s.workspace_id.as_deref());
        let layout_sids: std::collections::HashSet<String> = self
            .layout
            .as_ref()
            .map(|l| {
                crate::model::layout::ops::session_refs(l)
                    .into_iter()
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let target_ws = crate::model::layout::sync::resolve_layout_workspace_id(
            anchor,
            active_sid.as_deref(),
            active_ws,
            &layout_sids,
        );
        if let Some((ws_id, seq)) = self.layout_sync.ensure_workspace(target_ws.as_deref()) {
            self.ask(super::Request::WorkspaceLayout {
                workspace_id: ws_id,
                seq,
            });
        }
    }

    pub(in crate::ui) fn poll_layout_sync(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        self.clock_now = clock;
        if let Some((ws_id, seq, request)) =
            self.layout_sync.poll_flush(clock, self.layout.as_ref())
        {
            self.ask(super::Request::SaveWorkspaceLayout {
                workspace_id: ws_id,
                seq,
                request,
            });
        }
        if let Some(due) = self.layout_sync.debounce_due {
            tx.wake_at_key(crate::ui::LAYOUT_SYNC_WAKE, due);
        }
        false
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
            if self.overview.is_open("processes")
                && self.overview.watching_bot().as_deref() == Some(bot.id.as_str())
                && self.chats.get(&bot.session_id).is_some_and(|c| {
                    c.processes
                        .list
                        .iter()
                        .any(crate::model::processes::is_running)
                })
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
                    && self.selected_bot_id().is_none()
                {
                    // The reconnect's own pick of the chat does not cancel its reopening of
                    // the session that was open over it.
                    let reopen_managed = self.reopen_managed.clone();
                    self.select(&id);
                    self.reopen_managed = reopen_managed;
                }
                self.reopen_managed_session(true);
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
                }
            }
            Reply::Favorites(list) => self.favorites = list.ok().or(self.favorites.take()),
            Reply::Engines(list) => {
                if let Ok(list) = list {
                    self.engines = list;
                }
            }
            Reply::FavoritesSet { previous, result } => self.favorites_saved(previous, result),
            Reply::SessionPinned {
                session_id,
                seq,
                result,
            } => {
                if let Some((expected, confirmed)) = self.pin_pending.get_mut(&session_id) {
                    if *expected != seq {
                        // A stale successful reply updates the confirmed baseline so a later
                        // failure rolls back to what the server actually holds.
                        if let Ok(updated) = result {
                            *confirmed = updated.pinned_at;
                        }
                    } else if let Some((_, prev_pinned_at)) = self.pin_pending.remove(&session_id) {
                        match result {
                            Ok(updated) => {
                                self.overview
                                    .store
                                    .set_session_pinned_at(&session_id, updated.pinned_at);
                            }
                            Err(err) => {
                                self.overview
                                    .store
                                    .set_session_pinned_at(&session_id, prev_pinned_at);
                                self.show_toast(err, kit::ToastTone::Error);
                            }
                        }
                    }
                }
            }
            Reply::ModelSet {
                session_id,
                model,
                previous,
                strategy,
                result,
            } => self.model_set(&session_id, &model, previous, strategy, result),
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
                if let Ok(list) = &processes {
                    self.note_process_snapshot(
                        &session_id,
                        list.iter()
                            .filter(|p| p.status == "running")
                            .map(|p| p.id.clone())
                            .collect(),
                    );
                }
                let refetch = if let Some(chat) = self.chats.get_mut(&session_id) {
                    chat.loading_processes = false;
                    let requested_at = chat.processes_requested_at_ms.take();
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
                            crate::model::processes::merge_snapshot(
                                &mut chat.processes,
                                list,
                                requested_at,
                            );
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
            Reply::ProcessLog { process_id, result } => {
                self.process_log_loaded(&process_id, result);
            }
            Reply::ProcessKill { process_id, result } => {
                self.process_log_killed(&process_id, result);
            }
            Reply::Messages {
                session_id,
                before,
                page,
            } => self.page(session_id, before, page),
            Reply::WorkspaceLayout {
                workspace_id,
                seq,
                result,
            } => {
                let now_ms = chrono::Utc::now().timestamp_millis().max(0) as u64;
                let fallback = self.focused_session_id().map(str::to_owned);
                if let Some(next) = self.layout_sync.apply_get_reply(
                    &workspace_id,
                    seq,
                    result,
                    fallback.as_deref(),
                    now_ms,
                    self.clock_now,
                ) {
                    let prev_sid = self.focused_session_id().map(str::to_owned);
                    let next_sid = crate::model::layout::ops::focused_session_id(Some(&next))
                        .map(str::to_owned);
                    if prev_sid != next_sid {
                        self.swap_draft(next_sid.as_deref());
                        if let Some(sid) = &next_sid
                            && !self.session_private(sid)
                        {
                            self.read_chat(sid);
                            self.load_processes(sid);
                        }
                        self.watch();
                    }
                    self.layout = Some(next);
                }
            }
            Reply::WorkspaceLayoutSaved {
                workspace_id,
                seq,
                result,
            } => {
                match self
                    .layout_sync
                    .apply_put_reply(&workspace_id, seq, result, self.clock_now)
                {
                    crate::model::layout::sync::PutOutcome::Ignored => {}
                    crate::model::layout::sync::PutOutcome::Saved(Some(next)) => {
                        self.layout = Some(next);
                    }
                    crate::model::layout::sync::PutOutcome::Saved(None) => {}
                    crate::model::layout::sync::PutOutcome::RetryConflict {
                        workspace_id,
                        seq,
                        request,
                        rebased,
                    } => {
                        self.layout = Some(rebased);
                        self.ask(super::Request::SaveWorkspaceLayout {
                            workspace_id,
                            seq,
                            request: *request,
                        });
                    }
                    crate::model::layout::sync::PutOutcome::Failed => {}
                }
            }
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
}
