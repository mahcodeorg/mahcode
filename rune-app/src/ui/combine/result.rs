//! Completion and result navigation, including source deletion before completion.

use super::{Answer, Job, Query, State, ToastTone};
use crate::ui::ActivePage;

pub(super) struct ResultLink {
    pub(super) toast: u64,
    pub(super) seconds: f64,
    target: String,
    pub(super) request: Option<u64>,
    pub(super) source: Option<Front>,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Front(Option<String>);

pub(super) struct DeletedSource {
    job_id: String,
    front: Option<Front>,
}

impl State {
    fn combine_front(&self) -> Option<Front> {
        (self.active_page == ActivePage::Chat
            && self.new_session_target().is_none()
            && !self.has_open_dialog()
            && !self.overlay_open()
            && !self.drawer.is_mounted()
            && !self.overview.sheet.is_mounted()
            && !self.onboarding.open)
            .then(|| Front(self.chat_id()))
    }

    pub(in crate::ui) fn invalidate_combine_result(&mut self) {
        if let Some(candidate) = &mut self.combine.deleted_source {
            candidate.front = None;
        }
        if let Some(result) = &mut self.combine.result {
            result.request = None;
            result.source = None;
        }
    }

    /// Source deletion changes the focused tab on its own. Preserve the resulting focus
    /// only when the deleted source was visible and belonged to a job in cleanup.
    pub(in crate::ui) fn combine_before_delete(&mut self, id: &str) -> Option<(String, bool)> {
        let front = self.combine_front();
        if let Some(candidate) = self.combine.deleted_source.take() {
            // Any later deletion, also of a source's child session or of an unrelated one,
            // only moves the focus on its own: what counts is that the person has not.
            let stayed = front.is_some() && candidate.front == front;
            return Some((candidate.job_id, stayed));
        }
        let job = self.combine.job(id)?;
        (job.status == "cleaning_up" && front.as_ref().and_then(|f| f.0.as_deref()) == Some(id))
            .then(|| (job.job_id.clone(), true))
    }

    pub(in crate::ui) fn combine_after_delete(&mut self, candidate: Option<(String, bool)>) {
        self.combine.deleted_source = candidate.map(|(job_id, eligible)| DeletedSource {
            job_id,
            front: eligible.then(|| self.combine_front()).flatten(),
        });
    }

    pub(super) fn take_deleted_source(&mut self, job_id: &str) -> Option<DeletedSource> {
        self.combine
            .deleted_source
            .take_if(|candidate| candidate.job_id == job_id)
    }

    pub(super) fn finish_combine(&mut self, job: Job) {
        if !self.combine.finished.insert(job.job_id.clone()) {
            return;
        }
        let deleted_source = self.take_deleted_source(&job.job_id);
        self.remove_combine(&job.job_id);
        let count = job.total.max(job.session_ids.len());
        let mut message = format!("Combined {count} sessions");
        let seconds = if job.error.is_some() { 20.0 } else { 6.0 };
        if let Some(error) = job.error {
            message.push_str(&format!(". {error}"));
        }
        self.show_toast(message, ToastTone::Info);
        if let Some(target) = job.target_session_id {
            let source = self.combine_front().filter(|front| {
                if let Some(deleted) = &deleted_source {
                    deleted.front.as_ref() == Some(front)
                } else {
                    front
                        .0
                        .as_ref()
                        .is_some_and(|id| job.session_ids.contains(id))
                }
            });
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

    pub(super) fn open_combine_result(&mut self) {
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

    pub(super) fn combine_target(&mut self, ticket: u64, id: &str, result: Result<Answer, String>) {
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
                    .as_ref()
                    .is_none_or(|source| self.combine_front().as_ref() == Some(source))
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
