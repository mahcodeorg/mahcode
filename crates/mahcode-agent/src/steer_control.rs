//! The messages sent into a running turn that it has not taken yet, and which
//! of them the user wants delivered now. One per turn, shared by whoever sends
//! the steer (the daemon) and whoever takes it (the runner or an external
//! engine loop), so "still waiting" has a single answer.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard};

use mahcode_core::event::WaitingMessage;
use mahcode_core::MessageId;
use tokio::sync::watch;

type Listener = Box<dyn Fn(Vec<WaitingMessage>, Vec<MessageId>) + Send + Sync>;

#[derive(Clone)]
pub struct WaitingSteers {
    inner: Arc<Inner>,
}

struct Inner {
    messages: Mutex<Vec<WaitingMessage>>,
    /// True while a waiting message is to be delivered now.
    forced: watch::Sender<bool>,
    listener: Option<Listener>,
}

impl Default for WaitingSteers {
    fn default() -> Self {
        Self::build(None)
    }
}

impl WaitingSteers {
    /// `listener` receives the new list and the ids just taken on every change.
    pub fn with_listener(
        listener: impl Fn(Vec<WaitingMessage>, Vec<MessageId>) + Send + Sync + 'static,
    ) -> Self {
        Self::build(Some(Box::new(listener)))
    }

    fn build(listener: Option<Listener>) -> Self {
        Self {
            inner: Arc::new(Inner {
                messages: Mutex::new(Vec::new()),
                forced: watch::Sender::new(false),
                listener,
            }),
        }
    }

    fn messages(&self) -> MutexGuard<'_, Vec<WaitingMessage>> {
        self.inner.messages.lock().expect("waiting steers lock poisoned")
    }

    /// Run `change` and, when it reports a difference, tell everyone. The lock
    /// is held throughout so lists arrive in the order they were made.
    fn update(&self, change: impl FnOnce(&mut Vec<WaitingMessage>) -> bool, taken: &[MessageId]) -> bool {
        let mut messages = self.messages();
        if !change(&mut messages) {
            return false;
        }
        self.inner.forced.send_replace(messages.iter().any(|m| m.forcing));
        if let Some(listener) = &self.inner.listener {
            listener(messages.clone(), taken.to_vec());
        }
        true
    }

    pub fn list(&self) -> Vec<WaitingMessage> {
        self.messages().clone()
    }

    /// A message was handed to the turn. Adding an id again changes nothing.
    pub fn add(&self, id: MessageId, content: &str, can_force: bool) {
        self.update(
            |messages| {
                if messages.iter().any(|m| m.id == id) {
                    return false;
                }
                let content = content.to_string();
                messages.push(WaitingMessage {
                    id,
                    content,
                    can_force,
                    forcing: false,
                    after_compaction: false,
                    hold_reason: None,
                    resume_at: None,
                    origin_session_id: None,
                    origin_title: None,
                    via: None,
                });
                true
            },
            &[],
        );
    }

    pub fn allow_force(&self, id: MessageId) {
        self.update(
            |messages| {
                let entry = messages.iter_mut().find(|m| m.id == id && !m.can_force);
                entry.map(|m| m.can_force = true).is_some()
            },
            &[],
        );
    }

    /// Ask for a waiting message to be delivered now. `false`, and nothing
    /// happens, when it was already taken or cannot be forced.
    pub fn force(&self, id: MessageId) -> bool {
        let mut waiting = false;
        self.update(
            |messages| {
                let Some(entry) = messages.iter_mut().find(|m| m.id == id && m.can_force) else {
                    return false;
                };
                waiting = true;
                !std::mem::replace(&mut entry.forcing, true)
            },
            &[],
        );
        waiting
    }

    /// The turn is taking `id`: from here on [`Self::force`] is a no-op. Report
    /// the outcome with [`Self::remove`].
    pub fn claim(&self, id: MessageId) {
        let mut messages = self.messages();
        if let Some(entry) = messages.iter_mut().find(|m| m.id == id) {
            entry.can_force = false;
            entry.forcing = false;
        }
        self.inner.forced.send_replace(messages.iter().any(|m| m.forcing));
    }

    /// Drop `ids` from the list; `taken` when the agent received them.
    pub fn remove(&self, ids: &[MessageId], taken: bool) {
        let gone: HashSet<_> = ids.iter().copied().collect();
        self.update(
            |messages| {
                let before = messages.len();
                messages.retain(|m| !gone.contains(&m.id));
                messages.len() != before
            },
            if taken { ids } else { &[] },
        );
    }

    /// The turn is over: nothing waits for it any more.
    pub fn clear(&self) {
        self.update(
            |messages| {
                let any = !messages.is_empty();
                messages.clear();
                any
            },
            &[],
        );
    }

    /// Resolves once a waiting message is to be delivered now.
    pub async fn forced(&self) {
        let mut forced = self.inner.forced.subscribe();
        // The sender lives in `self`, so this cannot fail.
        let _ = forced.wait_for(|forced| *forced).await;
    }
}

#[cfg(test)]
#[path = "steer_control_tests.rs"]
mod tests;
