//! Selection, daemon job reconciliation, and result navigation.

mod dialog;
mod view;

pub(in crate::ui) use dialog::dialog;
pub(in crate::ui) use view::{banner, card, toast, toolbar};

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use rune::TextEdit;

use super::kit::ToastTone;
use super::{ActivePage, Request, State};
use crate::model::combine::{Answer, Job, Query, Start};
use crate::model::overview::api::Want;
use crate::model::overview::types::Session;
use crate::model::wire::Event;

#[derive(Default)]
pub struct CombineUi {
    pub(super) dialog: Option<Dialog>,
    pub(super) touch_selection: bool,
    jobs: BTreeMap<String, Job>,
    by_session: HashMap<String, String>,
    revisions: HashMap<String, u64>,
    seq: u64,
    listing: u64,
    listed: bool,
    finished: HashSet<String>,
    pending: HashMap<String, u64>,
    result: Option<ResultLink>,
}

pub(super) struct Dialog {
    ids: Vec<String>,
    title: TextEdit,
    delete_sources: bool,
    save_memory: bool,
    pending: Option<u64>,
    error: Option<String>,
}

struct ResultLink {
    toast: u64,
    seconds: f64,
    target: String,
    request: Option<u64>,
    source: Option<String>,
}

impl CombineUi {
    fn next(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    fn set_job(&mut self, id: &str, job: Option<Job>) {
        if let Some(old) = self.jobs.remove(id) {
            for source in old.session_ids {
                if self.by_session.get(&source).is_some_and(|job| job == id) {
                    self.by_session.remove(&source);
                }
            }
        }
        if let Some(job) = job {
            for source in &job.session_ids {
                self.by_session.insert(source.clone(), id.to_owned());
            }
            self.jobs.insert(id.to_owned(), job);
        }
    }

    pub(super) fn toast_seconds(&self, id: u64) -> Option<f64> {
        self.result
            .as_ref()
            .filter(|link| link.toast == id)
            .map(|link| link.seconds)
    }

    pub fn job(&self, session_id: &str) -> Option<&Job> {
        self.by_session
            .get(session_id)
            .and_then(|id| self.jobs.get(id))
    }
}

impl State {
    fn combine_sources<'a>(&'a self, ids: &[String]) -> Result<Vec<&'a Session>, &'static str> {
        if ids.len() < 2 {
            return Err("Select at least 2 sessions to combine");
        }
        let sources = ids
            .iter()
            .map(|id| self.overview.store.session(id))
            .collect::<Option<Vec<_>>>()
            .ok_or("One or more selected sessions could not be found")?;
        if sources
            .iter()
            .any(|s| s.project_id != sources[0].project_id)
        {
            return Err("Selected sessions must belong to the same project");
        }
        for source in &sources {
            if self.bots.iter().any(|b| b.session_id == source.id) {
                return Err("Bot backing sessions cannot be combined");
            }
            if self.running(&source.id) {
                return Err("Wait for running sessions to finish before combining");
            }
            if source.summarizing
                || source.compacting
                || self.session_locked(&source.id)
                || matches!(
                    source.activity.as_deref(),
                    Some("handoff" | "migrating" | "summarizing")
                )
                || (source.activity.as_deref() == Some("combining") && !self.combine.listed)
            {
                return Err("One or more selected sessions are currently locked");
            }
        }
        Ok(sources)
    }

    fn combine_selection(&self) -> Vec<String> {
        let mut ids: Vec<_> = self
            .sidebar
            .session_selection
            .selected
            .iter()
            .cloned()
            .collect();
        ids.sort();
        ids
    }

    pub fn combine_eligibility(&self) -> Result<(), &'static str> {
        self.combine_sources(&self.combine_selection()).map(|_| ())
    }

    pub fn open_combine_dialog(&mut self) {
        let ids = self.combine_selection();
        if self.combine_sources(&ids).is_ok() {
            self.combine.dialog = Some(Dialog {
                ids,
                title: TextEdit::new(""),
                delete_sources: true,
                save_memory: true,
                pending: None,
                error: None,
            });
        }
    }

    pub(super) fn combine_navigation(&mut self) {
        self.close_combine_dialog();
        if let Some(result) = &mut self.combine.result {
            result.request = None;
            result.source = None;
        }
    }

    pub fn close_combine_dialog(&mut self) {
        if self
            .combine
            .dialog
            .as_ref()
            .is_some_and(|d| d.pending.is_none())
        {
            self.combine.dialog = None;
        }
    }

    pub fn start_combine(&mut self) {
        let Some(dialog) = self.combine.dialog.as_ref().filter(|d| d.pending.is_none()) else {
            return;
        };
        if let Err(reason) = self.combine_sources(&dialog.ids) {
            self.combine.dialog.as_mut().unwrap().error = Some(reason.to_owned());
            return;
        }
        let title = dialog.title.text.trim();
        let start = Start {
            session_ids: dialog.ids.clone(),
            delete_sources: dialog.delete_sources,
            save_memory: dialog.save_memory,
            title: (!title.is_empty()).then(|| title.to_owned()),
        };
        let ticket = self.ask_combine(Query::Start(start));
        let dialog = self.combine.dialog.as_mut().unwrap();
        dialog.pending = Some(ticket);
        dialog.error = None;
    }

    fn ask_combine(&mut self, query: Query) -> u64 {
        let ticket = self.combine.next();
        self.ask(Request::Combine { ticket, query });
        ticket
    }

    pub(in crate::ui) fn refresh_combine(&mut self) {
        self.combine.listing = self.ask_combine(Query::List);
    }

    fn change_combine(&mut self, id: &str, resume: bool) {
        if !self.combine.jobs.contains_key(id) || self.combine.pending.contains_key(id) {
            return;
        }
        let ticket = self.ask_combine(if resume {
            Query::Resume(id.to_owned())
        } else {
            Query::Cancel(id.to_owned())
        });
        self.combine.pending.insert(id.to_owned(), ticket);
    }

    pub(in crate::ui) fn combine_reply(
        &mut self,
        ticket: u64,
        query: Query,
        result: Result<Answer, String>,
    ) {
        match &query {
            Query::List if self.combine.listing != ticket => return,
            Query::Start(_) => {
                if self.combine.dialog.as_ref().and_then(|d| d.pending) == Some(ticket) {
                    if result.is_ok() {
                        self.combine.dialog = None;
                        self.sidebar.session_selection = Default::default();
                        self.combine.touch_selection = false;
                    } else if let Some(dialog) = &mut self.combine.dialog {
                        dialog.pending = None;
                        dialog.error = result.err();
                        self.refresh_combine();
                        return;
                    }
                }
            }
            Query::Cancel(id) | Query::Resume(id) => {
                if self.combine.pending.get(id) != Some(&ticket) {
                    return;
                }
                self.combine.pending.remove(id);
            }
            Query::Target(id) => {
                self.combine_target(ticket, id, result);
                return;
            }
            Query::List => {}
        }
        match result {
            Ok(Answer::Jobs(jobs)) => {
                self.combine.listed = true;
                let mut missing: BTreeSet<_> = self.combine.jobs.keys().cloned().collect();
                for job in jobs {
                    missing.remove(&job.job_id);
                    self.accept_combine_job(ticket, job);
                }
                let mut removed = false;
                for id in missing {
                    if self
                        .combine
                        .revisions
                        .get(&id)
                        .is_none_or(|&rev| rev <= ticket)
                    {
                        self.combine.set_job(&id, None);
                        self.combine.revisions.insert(id, ticket);
                        removed = true;
                    }
                }
                if removed {
                    self.request(Want::Sessions);
                }
            }
            Ok(Answer::Job(job)) => self.accept_combine_job(ticket, job),
            Ok(Answer::Cancelled(id)) => self.remove_combine(&id),
            Err(error) if !matches!(query, Query::List) => {
                self.show_toast(error, ToastTone::Error);
                self.refresh_combine();
            }
            _ => {}
        }
    }

    fn accept_combine_job(&mut self, ticket: u64, mut job: Job) {
        let id = job.job_id.clone();
        if self
            .combine
            .revisions
            .get(&id)
            .is_some_and(|&rev| rev > ticket)
        {
            return;
        }
        if job.status == "done" {
            self.finish_combine(job);
            return;
        }
        if let Some(old) = self.combine.jobs.get(&id)
            && old.status == job.status
            && old.completed == job.completed
        {
            job.retry = old.retry.clone();
            job.queued = old.queued;
        }
        self.combine.revisions.insert(id.clone(), ticket);
        self.combine.set_job(&id, Some(job));
    }

    pub(in crate::ui) fn combine_event(&mut self, event: Event) {
        match event {
            Event::SessionCombineUpdated { job } => {
                if job.status == "done" {
                    self.finish_combine(job);
                } else if !self.combine.finished.contains(&job.job_id) {
                    let id = job.job_id.clone();
                    let revision = self.combine.next();
                    self.combine.revisions.insert(id.clone(), revision);
                    self.combine.set_job(&id, Some(job));
                }
            }
            Event::SessionCombineRemoved { job_id } => self.remove_combine(&job_id),
            Event::SessionCombineRetry { job_id, retry } => {
                self.update_combine_notice(&job_id, |job| job.retry = Some(retry));
            }
            Event::SessionCombineQueued { job_id, waiting } => {
                self.update_combine_notice(&job_id, |job| {
                    job.queued = waiting;
                    if waiting {
                        job.retry = None;
                    }
                });
            }
            _ => {}
        }
    }

    fn update_combine_notice(&mut self, id: &str, update: impl FnOnce(&mut Job)) {
        if let Some(job) = self.combine.jobs.get_mut(id) {
            update(job);
            // The list route does not carry live queue or retry notices.
        } else {
            self.refresh_combine();
        }
    }

    fn remove_combine(&mut self, id: &str) {
        let revision = self.combine.next();
        self.combine.revisions.insert(id.to_owned(), revision);
        self.combine.set_job(id, None);
        self.request(Want::Sessions);
    }

    fn combine_source_in_front(&self, id: &str) -> bool {
        self.chat_id().as_deref() == Some(id)
            && self.active_page == ActivePage::Chat
            && self.new_session_target().is_none()
            && !self.has_open_dialog()
            && !self.overlay_open()
            && !self.drawer.is_mounted()
            && !self.overview.sheet.is_mounted()
            && !self.onboarding.open
    }

    fn finish_combine(&mut self, job: Job) {
        if !self.combine.finished.insert(job.job_id.clone()) {
            return;
        }
        self.remove_combine(&job.job_id);
        let count = job.total.max(job.session_ids.len());
        let mut message = format!("Combined {count} sessions");
        let seconds = if job.error.is_some() { 20.0 } else { 6.0 };
        if let Some(error) = job.error {
            message.push_str(&format!(". {error}"));
        }
        self.show_toast(message, ToastTone::Info);
        if let Some(target) = job.target_session_id {
            let source = self
                .chat_id()
                .filter(|id| job.session_ids.contains(id) && self.combine_source_in_front(id));
            let request = source
                .as_ref()
                .map(|_| self.ask_combine(Query::Target(target.clone())));
            self.combine.result = Some(ResultLink {
                toast: self.toast_seq,
                seconds,
                target,
                request,
                source,
            });
        }
    }

    fn open_combine_result(&mut self) {
        let Some(link) = self.combine.result.as_ref().filter(|link| {
            self.toast
                .as_ref()
                .is_some_and(|toast| toast.id == link.toast)
        }) else {
            return;
        };
        let request = self.ask_combine(Query::Target(link.target.clone()));
        let link = self.combine.result.as_mut().unwrap();
        link.request = Some(request);
        link.source = None;
    }

    fn combine_target(&mut self, ticket: u64, id: &str, result: Result<Answer, String>) {
        let Some(link) = self
            .combine
            .result
            .as_mut()
            .filter(|link| link.request == Some(ticket) && link.target == id)
        else {
            return;
        };
        link.request = None;
        let source = link.source.take();
        if let Ok(Answer::Target(session)) = result {
            if session.id == id {
                self.overview.store.upsert_session(*session);
                if source
                    .as_deref()
                    .is_none_or(|source| self.combine_source_in_front(source))
                {
                    self.open_listed(id);
                    self.dismiss_toast();
                }
            }
        } else if source.is_none()
            && let Err(error) = result
        {
            self.show_toast(error, ToastTone::Error);
        }
    }
}
