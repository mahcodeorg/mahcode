//! What the panel asks for and what comes back.

use std::time::Duration;

use super::Deleting;
use crate::model::overview::api::{Act, Data, McpMode, Outcome, Refusal, STILL_RUNNING, Want};
use crate::model::overview::quota::Provider;
use crate::model::overview::worker::{Command, Message};
use crate::model::sidebar::{api as sidebar_api, worker as sidebar_worker};
use crate::model::types::Bot;
use crate::ui::State;

/// Live events ask for the sessions sooner; polling covers the rest and a lost connection.
const SESSIONS_EVERY: Duration = Duration::from_secs(5);
const EVENTS_EVERY: Duration = Duration::from_secs(30);
/// The web's quota poll.
const QUOTA_EVERY: Duration = Duration::from_secs(120);

/// The quota meter that applies to a model id.
pub fn quota_want_for_model(model: &str, force: bool) -> Option<Want> {
    let provider = Provider::of(model)?;
    Some(Want::Quota {
        provider,
        model: if provider == Provider::Go {
            model.to_owned()
        } else {
            String::new()
        },
        force,
    })
}

/// The quota meter that applies to the bot's model.
pub fn quota_want(bot: &Bot, force: bool) -> Option<Want> {
    let model = bot.selected_model.as_deref()?;
    quota_want_for_model(model, force)
}

/// The sections a bot's panel has, as far as they are read.
fn wants(bot: &Bot, mcp: McpMode, force: bool) -> Vec<Want> {
    let id = || bot.id.clone();
    let mut wants = vec![
        Want::Sessions,
        Want::Models,
        Want::Utility,
        Want::Schedules(id()),
    ];
    if bot.details.context_enabled && !bot.private {
        wants.push(Want::Context(id()));
    }
    if bot.personal() {
        wants.extend([Want::Telegram, Want::Blocked(id())]);
    } else {
        wants.push(Want::Mailbox(id()));
    }
    if shows_mcp(bot) {
        wants.push(Want::Mcp {
            session: bot.session_id.clone(),
            mode: mcp,
        });
    }
    wants.extend(quota_want(bot, force));
    wants
}

pub fn shows_mcp(bot: &Bot) -> bool {
    !bot.personal() || bot.details.permissions.get("mcp") == Some(&true)
}

impl State {
    pub(in crate::ui) fn request(&mut self, want: Want) {
        // The sidebar's worker reads the sessions for the whole app.
        if want == Want::Sessions && self.sidebar.connected() {
            self.overview.store.loading(&want);
            let command = sidebar_worker::Command::Fetch(sidebar_api::Want::Sessions);
            self.sidebar.ask(command);
            return;
        }
        // Without a worker nobody answers, so nothing may show as loading.
        if self.overview.connected() {
            self.overview.store.loading(&want);
        }
        self.overview.send(Command::Fetch(want));
    }

    fn bot_by_id(&self, id: &str) -> Option<&Bot> {
        self.bots.iter().find(|b| b.id == id)
    }

    fn watch_list(&self, wants: &[Want]) -> Vec<(Want, Duration)> {
        let mut watch = Vec::new();
        if !self.sidebar.connected() {
            watch.push((Want::Sessions, SESSIONS_EVERY));
        }
        for want in wants {
            match want {
                Want::Context(_) | Want::Mailbox(_) => watch.push((want.clone(), EVENTS_EVERY)),
                Want::Quota { .. } => watch.push((want.clone(), QUOTA_EVERY)),
                _ => {}
            }
        }
        watch
    }

    /// The panel came into view: read everything and keep it current while it stays.
    pub fn overview_shown(&mut self, bot_id: &str) {
        let Some(bot) = self.bot_by_id(bot_id) else {
            return;
        };
        let wants = wants(bot, McpMode::Cached, false);
        let watch = self.watch_list(&wants);
        for want in &wants {
            if let Want::Mcp { session, .. } = want {
                self.overview.discover.insert(session.clone());
            }
        }
        self.overview.watching = Some(super::Watching::Bot(bot_id.to_owned()));
        for want in wants {
            self.request(want);
        }
        self.overview.send(Command::Watch(watch));
    }

    /// A session's card came into view: the same reads and watch as a bot's panel.
    pub fn session_overview_shown(&mut self, session_id: &str) {
        self.session_overview_open(session_id, false);
    }

    /// Reconnect read for an open session card: re-reads sessions even if already cached.
    pub(in crate::ui) fn session_overview_reconnected(&mut self, session_id: &str) {
        self.session_overview_open(session_id, true);
    }

    fn session_overview_open(&mut self, session_id: &str, force_sessions: bool) {
        let quota = self
            .session_model(session_id)
            .and_then(|m| quota_want_for_model(&m, false));
        let mut wants = vec![
            Want::Models,
            Want::Mcp {
                session: session_id.to_owned(),
                mode: McpMode::Cached,
            },
        ];
        if force_sessions || self.overview.store.sessions().data.is_none() {
            wants.push(Want::Sessions);
        }
        wants.extend(quota);
        let watch = self.watch_list(&wants);
        self.overview.discover.insert(session_id.to_owned());
        self.overview.watching = Some(super::Watching::Session(session_id.to_owned()));
        for want in wants {
            self.request(want);
        }
        self.overview.send(Command::Watch(watch));
    }

    /// The card's Refresh.
    pub fn session_overview_refresh(&mut self, session_id: &str) {
        let quota = self
            .session_model(session_id)
            .and_then(|m| quota_want_for_model(&m, true));
        self.request(Want::Mcp {
            session: session_id.to_owned(),
            mode: McpMode::Refresh,
        });
        if let Some(quota) = quota {
            self.request(quota);
        }
    }

    /// Keeps the watched quota meter in sync when a bot's selected model changes or rolls back.
    pub(in crate::ui) fn quota_model_changed(
        &mut self,
        bot_id: &str,
        previous_model: Option<&str>,
    ) {
        if self.overview.watching_bot().as_deref() != Some(bot_id) {
            return;
        }
        let Some(bot) = self.bot_by_id(bot_id) else {
            return;
        };
        let old_quota = previous_model.and_then(|m| quota_want_for_model(m, false));
        let new_quota = quota_want(bot, false);
        if old_quota == new_quota {
            return;
        }
        let wants = wants(bot, McpMode::Cached, false);
        let watch = self.watch_list(&wants);
        if let Some(quota) = new_quota {
            self.request(quota);
        }
        self.overview.send(Command::Watch(watch));
    }

    /// The panel left the screen. Another bot's panel may already have taken over.
    pub fn overview_hidden(&mut self, bot_id: &str) {
        let matches = matches!(
            &self.overview.watching,
            Some(super::Watching::Bot(id) | super::Watching::Session(id)) if id == bot_id
        );
        if matches {
            self.overview.watching = None;
            self.overview.send(Command::Watch(Vec::new()));
        }
    }

    /// The refresh button.
    pub fn overview_refresh(&mut self) {
        let Some(bot) = self.bot() else {
            return;
        };
        for want in wants(bot, McpMode::Refresh, true) {
            self.request(want);
        }
    }

    pub fn check_mcp(&mut self) {
        if let Some(session) = self.bot().map(|b| b.session_id.clone()) {
            self.request(Want::Mcp {
                session,
                mode: McpMode::Refresh,
            });
        }
    }

    pub fn stop_session(&mut self, session_id: &str) {
        if self.overview.stopping.insert(session_id.to_owned()) {
            self.overview.said = None;
            self.overview
                .send(Command::Act(Act::Stop(session_id.to_owned())));
        }
    }

    /// Asks before deleting; nothing is sent until the dialog's button.
    pub fn ask_delete(&mut self, session_id: &str) {
        let Some(session) = self.overview.store.session(session_id) else {
            return;
        };
        self.overview.deleting = Some(Deleting {
            session_id: session_id.to_owned(),
            title: session.label(),
            busy: false,
            error: None,
        });
    }

    pub fn cancel_delete(&mut self) {
        self.overview.deleting = None;
    }

    pub fn confirm_delete(&mut self) {
        let Some(deleting) = &mut self.overview.deleting else {
            return;
        };
        if deleting.busy {
            return;
        }
        deleting.error = None;
        // It may have started again since the dialog opened.
        let running = self
            .overview
            .store
            .session(&deleting.session_id)
            .is_some_and(|s| s.running());
        if running {
            deleting.error = Some(STILL_RUNNING.to_owned());
            return;
        }
        deleting.busy = true;
        let act = Act::Delete(deleting.session_id.clone());
        self.overview.send(Command::Act(act));
    }

    pub fn compact_bot(&mut self) {
        if let Some(id) = self.bot().map(|b| b.id.clone())
            && self.overview.compacting.insert(id.clone())
        {
            self.overview.said = None;
            self.overview.send(Command::Act(Act::Compact(id)));
        }
    }

    pub fn check_mailbox(&mut self) {
        if let Some(id) = self.bot().map(|b| b.id.clone())
            && self.overview.checking_mail.insert(id.clone())
        {
            self.overview.said = None;
            self.overview.send(Command::Act(Act::CheckMailbox(id)));
        }
    }

    /// The daemon said a session changed: read the list now instead of at the next poll.
    pub(in crate::ui) fn overview_sessions_changed(&mut self) {
        // The sidebar lists sessions whether or not the panel is open.
        if self.sidebar.connected()
            || self.overview.watching.is_some()
            || self.managed_session_id().is_some()
        {
            self.request(Want::Sessions);
        }
    }

    /// The one way the panel's fresh data gets in.
    pub fn apply_overview(&mut self, message: Message) {
        match message {
            Message::Fetched(want, result) => self.fetched(want, result),
            Message::SessionsFetched(started, result) => {
                if let Ok(Data::Sessions(sessions)) = &result {
                    self.observe_session_attention(sessions, started);
                }
                self.fetched(Want::Sessions, result);
            }
            Message::Done(act, result) => self.done(act, result),
        }
    }

    fn fetched(&mut self, want: Want, result: Result<Data, String>) {
        let open = self
            .managed_session_id()
            .and_then(|id| self.overview.store.session(id))
            .map(|s| (s.updated_at.clone(), s.status.clone()));
        self.overview.store.apply(&want, result);
        match &want {
            Want::Mcp {
                session,
                mode: McpMode::Cached,
            } if self.overview.discover.remove(session) => {
                self.request(Want::Mcp {
                    session: session.clone(),
                    mode: McpMode::Auto,
                });
            }
            Want::Sessions => {
                self.handoffs_listed();
                self.register_listed_children();
                if let Some(overlay) = self.child_overlay.as_mut()
                    && overlay.chat.refresh_subagents(&self.overview.store)
                {
                    overlay.chat.revision += 1;
                }
                self.on_sessions_list_arrived();
                self.forget_gone_session_overlays();
                self.sessions_changed(open);
                self.reopen_managed_session(false);
                self.prune_stale_session_tabs();
                self.sync_layout_workspace();
                if let Some(id) = self.chat_id() {
                    if let Some(chat) = self.chats.get_mut(&id)
                        && chat.refresh_subagents(&self.overview.store)
                    {
                        chat.revision += 1;
                    }
                    self.count_session_in_front();
                }
            }
            Want::Context(bot_id) => {
                if let Some(ctx) = self.overview.store.context(bot_id).data.cloned() {
                    self.overview
                        .update_card
                        .sync_for_bot(bot_id, Some(&ctx), 0.0);
                    if let Some(ses) = self.overview.context_session.as_mut()
                        && ses.bot_id == *bot_id
                    {
                        ses.data = Some(ctx);
                    }
                }
            }
            _ => {}
        }
    }

    /// Keeps the session that is open in step with its entry.
    fn sessions_changed(&mut self, before: Option<(String, String)>) {
        let Some(id) = self.managed_session_id().map(str::to_owned) else {
            return;
        };
        let now = self
            .overview
            .store
            .session(&id)
            .map(|s| (s.updated_at.clone(), s.status.clone()));
        if before.is_some() && now.is_some() && before != now {
            self.read_chat(&id);
            self.rebuild(&id);
        } else if before.is_none() && now.is_some() {
            // Opened before the list knew it: now it does, so what a listed session loads
            // loads here, unless the session is private. The draft stays as it is.
            let private = self.overview.store.session(&id).is_some_and(|s| s.private);
            if !private {
                let chat = self.chats.entry(id.clone()).or_default();
                chat.at_bottom = true;
                chat.unseen = false;
                self.ask_git(&id);
                self.fetch_session_permission(&id);
                self.read_chat(&id);
                self.load_processes(&id);
            }
        }
    }

    fn done(&mut self, act: Act, result: Result<Outcome, Refusal>) {
        match act {
            Act::Stop(id) => {
                self.overview.stopping.remove(&id);
                if let Err(refusal) = result {
                    self.say(&id, format!("Could not stop: {}", refusal.message), true);
                }
                self.request(Want::Sessions);
            }
            Act::Delete(id) => {
                match result {
                    Ok(_) => {
                        self.overview.deleting = None;
                        self.overview.store.remove_session(&id);
                        self.chats.remove(&id);
                        if self.managed_session_id() == Some(id.as_str()) {
                            self.close_managed();
                        }
                        self.on_session_deleted(&id, false);
                        self.forget_session(&id);
                    }
                    Err(refusal) => {
                        if let Some(d) = &mut self.overview.deleting {
                            d.busy = false;
                            d.error = Some(refusal.message);
                        }
                    }
                }
                self.request(Want::Sessions);
            }
            Act::Compact(bot) => {
                self.overview.compacting.remove(&bot);
                match result {
                    Ok(outcome) => self.say(&bot, outcome.message, false),
                    Err(refusal) => self.say(&bot, refusal.message, true),
                }
                self.retry();
            }
            Act::CheckMailbox(bot) => {
                self.overview.checking_mail.remove(&bot);
                match result {
                    Ok(outcome) => {
                        let failed = outcome
                            .mailbox
                            .as_ref()
                            .and_then(|i| i.mailbox.as_ref())
                            .is_some_and(|m| m.last_error.is_some());
                        if let Some(info) = outcome.mailbox {
                            let want = Want::Mailbox(bot.clone());
                            self.overview.store.apply(&want, Ok(Data::Mailbox(info)));
                        }
                        self.say(&bot, outcome.message, failed);
                    }
                    Err(refusal) => self.say(&bot, refusal.message, true),
                }
            }
        }
    }

    /// Keeps what an action said for the bot or session it was about.
    fn say(&mut self, about: &str, words: String, failed: bool) {
        self.overview.said = Some((about.to_owned(), words, failed));
    }
}
