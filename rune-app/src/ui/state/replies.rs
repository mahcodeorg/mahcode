//! Reply handling and shared UI-state/compaction hydration for [`State`].

use super::{Reply, State};
use crate::model::overview::api::Want;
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
        self.tab_ui.confirmed_pinned_tabs = Some(doc.pinned_tabs.clone());
        let preserve_pins = self.tab_ui.pinned_sync_due.is_some()
            || self.tab_ui.pinned_in_flight
            || self.tab_ui.pinned_409_retry_pending;
        let local_pins = preserve_pins.then(|| self.sidebar.store.ui_state.pinned_tabs.clone());
        self.sidebar.store.ui_state = doc;
        if let Some(pins) = local_pins {
            self.sidebar.store.ui_state.pinned_tabs = pins;
        }
        self.sidebar.store.ui_state_loaded = true;
        self.sidebar.store.ui_state_error = None;
        self.app_settings.confirmed_sidebar_prefs =
            Some(self.sidebar.store.ui_state.prefs.sidebar.clone());
        self.sidebar.seed_collapsed();
        self.sort_bots();
        self.sync_layout_workspace();
        if self.tab_ui.pinned_409_retry_pending {
            self.tab_ui.pinned_409_retry_pending = false;
            self.tab_ui.pinned_in_flight = true;
            let items = self.sidebar.store.ui_state.pinned_tabs.clone();
            self.put_ui_state_from(
                serde_json::json!({ "pinned_tabs": items }),
                crate::model::settings::types::UiStateSaveOrigin::Tabs,
            );
        }
        true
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
        if self.layout_sync.in_flight_put.is_none()
            && self.layout_sync.dirty
            && let Some(due) = self.layout_sync.debounce_due
        {
            tx.wake_at_key(crate::ui::LAYOUT_SYNC_WAKE, due.max(clock));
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
        if self.chat_id().is_some_and(|id| {
            crate::ui::handoff::card::view_of(self, &id).is_some_and(|c| c.error.is_none())
        }) {
            return true;
        }
        if self.transcript_visible(false)
            && let Some(bot) = self.bot()
        {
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
        // A managed session has a clock of its own, not its bot's.
        if self.transcript_visible(false)
            && let Some(id) = self.managed_session_id()
            && self
                .overview
                .store
                .session(id)
                .is_some_and(|x| x.compacting || x.summarizing || self.running(id))
        {
            return true;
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
            || (self.transcript_visible(false)
                && self.chat().is_some_and(has_visible_running_subagent))
            || (self.transcript_visible(true)
                && self.child_overlay.as_ref().is_some_and(|o| {
                    let fallback = self.child_stack.last().and_then(|c| c.status);
                    o.status(fallback) == crate::model::subagent::ChildStatus::Running
                        || has_visible_running_subagent(&o.chat)
                }))
    }

    pub(in crate::ui) fn transcript_visible(&self, in_overlay: bool) -> bool {
        self.active_page == super::ActivePage::Chat
            && !self.app_settings.open
            && (in_overlay
                || self.child_overlay.is_none()
                || self.drawer.window_width() >= crate::ui::NARROW)
    }

    /// Merges compaction/migration elapsed start time, stage, and words from `GET /api/bots`:
    /// never fewer words, never an earlier stage, and keeps the known start time unless it
    /// differs by more than 2 seconds.
    pub(super) fn hydrate_summary_progress(&mut self) {
        for bot in &self.bots {
            if !bot.compacting && !bot.summarizing {
                continue;
            }
            if let Some(snap) = &bot.summary_progress {
                let chat = self.chats.entry(bot.session_id.clone()).or_default();
                // A switch compacts inside itself: its own clock is the one shown.
                let elapsed_ms = if bot.summarizing {
                    snap.migration_ms
                } else {
                    snap.compaction_ms
                };
                chat.merge_summary(snap, elapsed_ms);
            }
        }
    }

    pub fn apply(&mut self, reply: Reply) {
        match reply {
            Reply::Combine {
                ticket,
                query,
                result,
            } => self.combine_reply(ticket, query, result),
            Reply::WorkspaceCreated { token, result } => self.workspace_created(token, result),
            Reply::WorkspacePatched {
                workspace_id,
                seq,
                result,
            } => self.on_workspace_patched(workspace_id, seq, result),
            Reply::WorkspaceDeleted {
                workspace_id,
                token,
                result,
            } => self.on_workspace_delete_reply(workspace_id, token, result),
            Reply::ProjectDeleted {
                project_id,
                token,
                result,
            } => self.on_project_delete_reply(project_id, token, result),
            Reply::ProjectCreated { token, result } => self.project_created(token, result),
            Reply::SessionCreated { key, token, result } => {
                self.session_created(key, token, result, None);
            }
            Reply::BotsFetched(started, result) => {
                if let Ok(bots) = &result {
                    for bot in bots {
                        if let Some(chat) = self.chats.get_mut(&bot.session_id) {
                            chat.observe_attention(started, bot.attention.is_some());
                        }
                    }
                }
                self.apply(Reply::Bots(result));
            }
            Reply::Bots(Ok(bots)) => {
                self.setup_connected();
                if self.bots_loaded {
                    let next_bot_sids: std::collections::HashSet<&str> =
                        bots.iter().map(|b| b.session_id.as_str()).collect();
                    let gone: Vec<String> = self
                        .known_bot_sessions
                        .iter()
                        .filter(|sid| {
                            !next_bot_sids.contains(sid.as_str())
                                && self.overview.store.session(sid).is_none()
                        })
                        .cloned()
                        .collect();
                    for sid in gone {
                        self.on_session_deleted(&sid, true);
                    }
                }
                self.known_bot_sessions = bots.iter().map(|b| b.session_id.clone()).collect();
                self.bots = bots;
                self.mark_handing_off();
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
                    let reopen_child = self.reopen_child.take();
                    self.select(&id);
                    self.reopen_managed = reopen_managed;
                    self.reopen_child = reopen_child;
                }
                self.reopen_managed_session(true);
                self.reopen_child_when_ready();
                self.settle_running();
                self.send_queued();
                self.sync_layout_workspace();
                self.prune_stale_session_tabs();
                self.reread_bot_dialog();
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
            Reply::BotOrder(order) => match order {
                Ok(doc) => {
                    self.apply_ui_state_doc(doc, false);
                }
                Err(_) if self.tab_ui.pinned_409_retry_pending => {
                    self.tab_ui.pinned_409_retry_pending = false;
                    self.tab_ui.pinned_409_retried = false;
                    if self.tab_ui.pinned_sync_due.is_none()
                        && let Some(confirmed) = self.tab_ui.confirmed_pinned_tabs.clone()
                    {
                        self.sidebar.store.ui_state.pinned_tabs = confirmed;
                    }
                }
                Err(_) => {}
            },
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
            Reply::BotMade { ticket, result } => self.bot_made(ticket, result.map(|b| *b)),
            Reply::Models(models) => {
                if let Ok(models) = models {
                    self.choices = picker::deduplicate(&models);
                    self.models = models;
                }
            }
            Reply::ModelsRefreshed(result) => match result {
                Ok(models) => {
                    let count = models.len();
                    self.choices = picker::deduplicate(&models);
                    self.models = models;
                    self.show_toast(
                        format!("Model providers refreshed ({count} models)."),
                        crate::ui::kit::ToastTone::Info,
                    );
                }
                Err(err) => {
                    self.show_toast(
                        format!("Model refresh failed: {err}"),
                        crate::ui::kit::ToastTone::Error,
                    );
                }
            },
            Reply::MentionCatalog {
                session_id,
                token,
                result,
            } => {
                if self.chat_id().as_deref() == Some(session_id.as_str())
                    && token == self.composer_menu.mentions.catalog_seq
                {
                    match result {
                        Ok(items) => {
                            self.composer_menu.mentions.catalog =
                                crate::ui::composer_menu::mentions::CatalogStatus::Ready(items);
                        }
                        Err(err) => {
                            if !matches!(
                                self.composer_menu.mentions.catalog,
                                crate::ui::composer_menu::mentions::CatalogStatus::Ready(_)
                            ) {
                                self.composer_menu.mentions.catalog =
                                    crate::ui::composer_menu::mentions::CatalogStatus::Error(err);
                            }
                        }
                    }
                }
            }
            Reply::MentionFiles {
                session_id,
                token,
                result,
            } => {
                if self.chat_id().as_deref() == Some(session_id.as_str())
                    && token == self.composer_menu.mentions.file_seq
                {
                    match result {
                        Ok(files) => {
                            self.composer_menu.mentions.file_items = files
                                .into_iter()
                                .take(crate::ui::composer_menu::mentions::FILE_SEARCH_MENU_LIMIT)
                                .map(|entry| crate::model::mentions::MentionItem {
                                    kind: match entry.kind {
                                        crate::model::mentions::FileMatchKind::File => {
                                            crate::model::mentions::MentionKind::File
                                        }
                                        crate::model::mentions::FileMatchKind::Dir => {
                                            crate::model::mentions::MentionKind::Dir
                                        }
                                    },
                                    name: entry.path,
                                    description: String::new(),
                                    source: None,
                                })
                                .collect();
                            self.composer_menu.mentions.file_error = None;
                        }
                        Err(err) => {
                            self.composer_menu.mentions.file_items.clear();
                            self.composer_menu.mentions.file_error = Some(err);
                        }
                    }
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
                if let Some((expected, confirmed, _)) = self.pin_pending.get_mut(&session_id) {
                    if *expected != seq {
                        // A stale successful reply updates the confirmed baseline so a later
                        // failure rolls back to what the server actually holds.
                        if let Ok(updated) = result {
                            *confirmed = updated.pinned_at;
                        }
                    } else if let Some((_, prev_pinned_at, _)) =
                        self.pin_pending.remove(&session_id)
                    {
                        match result {
                            Ok(updated) => {
                                let pinned_at = updated.pinned_at;
                                self.overview
                                    .store
                                    .set_session_pinned_at(&session_id, pinned_at.clone());
                                self.session_actions
                                    .recent_confirmed
                                    .entry(session_id)
                                    .or_default()
                                    .pinned_at = Some(pinned_at);
                                self.mark_post_ok_refresh();
                            }
                            Err(err) => {
                                self.overview
                                    .store
                                    .set_session_pinned_at(&session_id, prev_pinned_at);
                                self.request(Want::Sessions);
                                self.show_toast(err, kit::ToastTone::Error);
                            }
                        }
                    }
                }
            }
            Reply::SessionRenamed {
                session_id,
                seq,
                result,
            } => self.on_session_renamed(session_id, seq, result),
            Reply::SessionArchived {
                session_id,
                archived,
                seq,
                result,
            } => self.on_session_archived(session_id, archived, seq, result),
            Reply::SessionMoved {
                session_id,
                seq,
                result,
            } => self.on_session_moved(session_id, seq, result),
            Reply::SessionReadSet {
                session_id,
                unread,
                seq,
                result,
            } => self.on_session_read_set(session_id, unread, seq, result),
            Reply::SessionForked { seq, result } => self.on_session_forked(seq, result),
            Reply::SessionDeleted {
                session_id,
                bulk_id,
                result,
            } => self.on_session_deleted_reply(session_id, bulk_id, result),
            Reply::ModelSet {
                session_id,
                model,
                previous,
                strategy,
                result,
            } => self.model_set(&session_id, &model, previous, strategy, result),
            Reply::SessionPermission { session_id, result } => {
                self.on_session_permission(session_id, result);
            }
            Reply::SessionPermissionSet {
                session_id,
                permission_mode,
                seq,
                result,
            } => self.on_session_permission_set(session_id, permission_mode, seq, result),
            Reply::Preview {
                session_id,
                message_id,
                preview,
            } => self.previewed(&session_id, &message_id, preview),
            Reply::Migration { session_id, record } => self.summary_read(&session_id, record),
            Reply::HandoffModel { ticket, result } => {
                self.handoff_preference_read(ticket, result);
            }
            Reply::HandoffRecord { session_id, record } => {
                self.handoff_record_read(&session_id, record);
            }
            Reply::Branch {
                session_id,
                seq,
                status,
            } => self.git_read(&session_id, seq, status),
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
                    if let Some(overlay) = self
                        .child_overlay
                        .as_mut()
                        .filter(|o| o.session_id == session_id)
                    {
                        for process in list {
                            overlay.chat.record_process(
                                process.tool_call_id.as_deref(),
                                &process.status,
                                process.exit_code,
                            );
                        }
                        crate::model::processes::merge_snapshot(
                            &mut overlay.chat.processes,
                            list.clone(),
                            None,
                        );
                    }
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
                // With no saved layout: the chat on screen, else the workspace's most recent.
                let fallback = self
                    .focused_session_id()
                    .filter(|sid| {
                        self.session_workspace(sid)
                            .is_none_or(|own| own == workspace_id)
                    })
                    .map(str::to_owned)
                    .or_else(|| {
                        self.overview.store.sessions().data.and_then(|list| {
                            list.iter()
                                .filter(|s| {
                                    s.workspace_id.as_deref() == Some(workspace_id.as_str())
                                })
                                .max_by(|a, b| a.updated_at.cmp(&b.updated_at))
                                .map(|s| s.id.clone())
                        })
                    });
                let saved = result.as_ref().is_ok_and(|doc| doc.layout.is_some());
                if let Some(next) = self.layout_sync.apply_get_reply(
                    &workspace_id,
                    seq,
                    result,
                    fallback.as_deref(),
                    now_ms,
                    self.clock_now,
                ) {
                    self.adopt_layout(&workspace_id, saved, next, now_ms);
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
                        let prev_sid = self.focused_session_id().map(str::to_owned);
                        let next_sid = crate::model::layout::ops::focused_session_id(Some(&next))
                            .map(str::to_owned);
                        self.layout = Some(next);
                        self.after_tab_focus_change(prev_sid, next_sid);
                    }
                    crate::model::layout::sync::PutOutcome::Saved(None) => {}
                    crate::model::layout::sync::PutOutcome::RetryConflict {
                        workspace_id,
                        seq,
                        request,
                        rebased: _,
                    } => {
                        self.ask(super::Request::SaveWorkspaceLayout {
                            workspace_id,
                            seq,
                            request: *request,
                        });
                    }
                    crate::model::layout::sync::PutOutcome::Failed => {}
                }
            }
            Reply::ChildOlder {
                session_id,
                generation,
                seq,
                result,
            } => {
                self.apply_child_older(&session_id, generation, seq, result);
            }
            Reply::ChildSession {
                session_id,
                generation,
                seq,
                replace_only_when_persisted,
                result,
            } => self.apply_child_reply(
                session_id,
                generation,
                seq,
                replace_only_when_persisted,
                result,
            ),
        }
    }

    fn page(&mut self, session_id: String, before: Option<String>, page: Result<Page, String>) {
        let running = self.running(&session_id);
        let own = self.bots.iter().any(|b| b.session_id == session_id);
        if before.is_none() && page.is_ok() {
            self.telemetry_page_read(&session_id);
        }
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
                chat.subagents_dirty = true;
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
                let taken: Vec<String> = self
                    .held_files
                    .keys()
                    .filter(|id| stored.contains(id))
                    .cloned()
                    .collect();
                let before_len = self.outbox.items.len();
                self.outbox
                    .items
                    .retain(|m| m.session_id != session_id || !stored.contains(&m.id));
                if before_len != self.outbox.items.len() {
                    self.save();
                }
                for id in taken {
                    self.forget_held(&id);
                }
                self.rebuild(&session_id);
            }
        }
        if stale {
            self.reload(&session_id);
        }
    }
}

pub(in crate::ui) fn has_visible_running_subagent(chat: &super::Chat) -> bool {
    if chat.resolved_subagents.is_empty() {
        return false;
    }
    let Some(range) = &chat.visible_rows else {
        return false;
    };
    let end = range.end.min(chat.rows.len());
    let start = range.start.min(end);
    chat.rows[start..end].iter().any(|r| {
        matches!(
            &r.kind,
            crate::model::rows::RowKind::Tool { call, .. }
                if chat.resolved_subagents.get(&call.id).is_some_and(|sub| {
                    sub.status == crate::model::subagent::ChildStatus::Running
                        && sub.started_at_ms.is_some()
                })
        )
    })
}
