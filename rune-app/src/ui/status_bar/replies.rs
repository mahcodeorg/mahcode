//! What the status bar does with its reads and with live events.
//!
//! Every usage read carries a number, as in the web's `useUsageOverview` (`seqRef` and
//! `fullSeqRef`): a full read or a refresh-all makes every older answer obsolete, a refresh of one
//! provider only loses to a full one that began after it.

use std::collections::HashSet;

use crate::model::settings::types::{
    Command, Refusal, UsageHistory, UsageOverview, UsageProviderItem,
};
use crate::ui::State;

/// How many running sessions get their processes counted when the list arrives.
const PROCESS_SEED_LIMIT: usize = 12;

impl State {
    // ---- usage overview ------------------------------------------------------------------

    /// Reads the overview again. While one read is on its way, another one is only noted: the
    /// next one starts when that reply arrives, so a burst of `usage_updated` events is one
    /// request after the first, not one each.
    pub fn load_usage_overview(&mut self) {
        if self.status_bar.usage_load_seq.is_some() {
            self.status_bar.usage_dirty = true;
            return;
        }
        let sb = &mut self.status_bar;
        sb.usage_seq += 1;
        sb.usage_full_seq = sb.usage_seq;
        sb.usage_load_seq = Some(sb.usage_seq);
        let seq = sb.usage_seq;
        self.preferences
            .send_global(Command::LoadUsageOverview { seq });
    }

    pub(crate) fn usage_overview_loaded(
        &mut self,
        seq: u64,
        result: Result<UsageOverview, Refusal>,
    ) {
        self.app_settings.usage_loading = false;
        let mine = self.status_bar.usage_load_seq == Some(seq);
        if mine {
            self.status_bar.usage_load_seq = None;
        }
        if seq == self.status_bar.usage_full_seq {
            self.apply_usage_result(result);
        }
        if mine && std::mem::take(&mut self.status_bar.usage_dirty) {
            self.load_usage_overview();
        }
    }

    pub(crate) fn usage_refreshed_all(&mut self, seq: u64, result: Result<UsageOverview, Refusal>) {
        for id in std::mem::take(&mut self.status_bar.usage_refresh_all_ids) {
            self.status_bar.usage_refreshing.remove(&id);
        }
        if seq == self.status_bar.usage_full_seq {
            self.apply_usage_result(result);
        }
    }

    pub(crate) fn usage_provider_refreshed(
        &mut self,
        provider: String,
        seq: u64,
        result: Result<UsageProviderItem, Refusal>,
    ) {
        self.status_bar.usage_refreshing.remove(&provider);
        if self.status_bar.usage_full_seq > seq {
            return;
        }
        match result {
            Ok(item) => {
                self.status_bar.usage_errors.remove(&provider);
                match &mut self.app_settings.usage_overview {
                    Some(overview) => match overview.providers.iter_mut().find(|p| p.id == item.id)
                    {
                        Some(slot) => *slot = item,
                        None => overview.providers.push(item),
                    },
                    None => {
                        self.app_settings.usage_overview = Some(UsageOverview {
                            providers: vec![item],
                        });
                    }
                }
            }
            Err(err) if err.status == 404 => self.app_settings.usage_overview = None,
            // One provider's failure belongs to that provider, not to Settings → Quota.
            Err(err) => {
                self.status_bar.usage_errors.insert(provider, err.message);
            }
        }
    }

    /// A full answer replaces the overview; no usage route at all (404) means none, as in the web.
    fn apply_usage_result(&mut self, result: Result<UsageOverview, Refusal>) {
        match result {
            Ok(overview) => {
                self.app_settings.usage_overview = Some(overview);
                self.app_settings.usage_error = None;
            }
            Err(err) if err.status == 404 => {
                self.app_settings.usage_overview = None;
                self.app_settings.usage_error = None;
            }
            Err(err) => self.app_settings.usage_error = Some(err.message),
        }
    }

    // ---- usage history -------------------------------------------------------------------

    pub(crate) fn usage_history_loaded(
        &mut self,
        provider: &str,
        window: &str,
        days: u32,
        result: Result<UsageHistory, Refusal>,
    ) {
        let sb = &mut self.status_bar;
        // A late answer for another provider, window or range is not for what is shown.
        if sb.history_provider.as_deref() != Some(provider)
            || sb.history_window.as_deref() != Some(window)
            || sb.range_days() != days
        {
            return;
        }
        sb.history_loading = false;
        match result {
            Ok(history) => {
                sb.history_data = Some(history);
                sb.history_error = None;
            }
            Err(err) => {
                sb.history_data = None;
                sb.history_error = Some(err.message);
            }
        }
    }

    // ---- relay ---------------------------------------------------------------------------

    pub(crate) fn relay_status_loaded(
        &mut self,
        result: Result<crate::model::settings::types::RelayStatus, Refusal>,
    ) {
        if let Ok(status) = result {
            let next = (status.state != "disabled").then_some(status);
            if self.status_bar.relay != next {
                self.status_bar.relay = next;
            }
        }
    }

    /// The window got focus back: the web reads usage and the relay again then.
    pub(crate) fn status_bar_refocused(&mut self) {
        if !self.online {
            return;
        }
        self.load_usage_overview();
        self.preferences.send_global(Command::LoadRelayStatus);
        self.recount_known_processes();
    }

    // ---- running processes ---------------------------------------------------------------

    /// A process of a session began or ended, as a live event says.
    pub(crate) fn note_process(&mut self, session_id: &str, process_id: &str, running: bool) {
        let sb = &mut self.status_bar;
        if sb.proc_inflight.contains(session_id) {
            // The question on its way may have been answered before this happened.
            sb.proc_stale.insert(session_id.to_owned());
        }
        let set = sb.proc_running.entry(session_id.to_owned()).or_default();
        if running {
            set.insert(process_id.to_owned());
        } else {
            set.remove(process_id);
            if set.is_empty() {
                sb.proc_running.remove(session_id);
            }
        }
    }

    /// What a chat's own process read says about that session.
    pub(crate) fn note_process_snapshot(&mut self, session_id: &str, running: HashSet<String>) {
        if running.is_empty() {
            self.status_bar.proc_running.remove(session_id);
        } else {
            self.status_bar
                .proc_running
                .insert(session_id.to_owned(), running);
        }
    }

    /// Asks which processes of a session are running, without touching the chat's own state.
    pub fn count_session_processes(&mut self, session_id: &str) {
        if !self.status_bar.proc_inflight.insert(session_id.to_owned()) {
            self.status_bar.proc_stale.insert(session_id.to_owned());
            return;
        }
        self.preferences.send_global(Command::LoadSessionProcesses {
            session_id: session_id.to_owned(),
        });
    }

    pub(crate) fn session_processes_loaded(
        &mut self,
        session_id: String,
        result: Result<Vec<String>, String>,
    ) {
        if !self.status_bar.proc_inflight.remove(&session_id) {
            return;
        }
        if self.status_bar.proc_stale.remove(&session_id) {
            self.count_session_processes(&session_id);
            return;
        }
        if let Ok(ids) = result {
            self.note_process_snapshot(&session_id, ids.into_iter().collect());
        }
    }

    /// After the session list arrives: counts the processes of the sessions that are running.
    pub fn seed_running_processes(&mut self) {
        let to_seed: Vec<String> = self
            .overview
            .store
            .sessions()
            .data
            .unwrap_or(&[])
            .iter()
            .filter(|s| s.status == "running")
            .take(PROCESS_SEED_LIMIT)
            .filter(|s| !self.status_bar.process_seeded_sessions.contains(&s.id))
            .map(|s| s.id.clone())
            .collect();
        for id in to_seed {
            self.status_bar.process_seeded_sessions.insert(id.clone());
            self.count_session_processes(&id);
        }
    }

    /// A session changed state and nobody watches it: the daemon sends no process events for
    /// it, so ask again when it matters (it runs, or the bar counts something of it).
    pub(crate) fn recount_unwatched_processes(&mut self, session_id: &str, running: bool) {
        if self.watched().iter().any(|w| w == session_id) {
            return;
        }
        if running || self.status_bar.proc_running.contains_key(session_id) {
            self.count_session_processes(session_id);
        }
    }

    /// The connection came back: whatever was counted may be out of date.
    pub(crate) fn reset_process_counts(&mut self) {
        let sb = &mut self.status_bar;
        sb.proc_running.clear();
        sb.process_seeded_sessions.clear();
        sb.proc_inflight.clear();
        sb.proc_stale.clear();
        self.seed_running_processes();
    }

    /// The window got focus back: sessions the bar counts processes of may have changed quietly.
    pub(crate) fn recount_known_processes(&mut self) {
        let ids: Vec<String> = self.status_bar.proc_running.keys().cloned().collect();
        for id in ids {
            self.recount_unwatched_processes(&id, false);
        }
    }
}
