//! Messages sent into a running external-engine turn: fed to the engine's
//! stdin where it takes them, deferred to a follow-up turn where it does not,
//! and forced in when the user asks ("Interrupt and send now").
//!
//! What can honestly be called waiting differs per engine. Claude Code takes a
//! queued message when the calls of its current step have returned, so it
//! certainly waits while a call that was running when it was sent still runs.
//! Codex reads one prompt: a later message waits until the process ends.
//! Antigravity gives no sign of when it reads one, so nothing is shown.

use std::collections::HashSet;

use mahcode_agent::WaitingSteers;
use mahcode_agent::runner::SteerInput;
use mahcode_core::{MessageId, SessionId};
use tokio::io::AsyncWriteExt;
use tokio::process::ChildStdin;

use crate::AppState;
use crate::db::SessionRecord;
use crate::external_events::TurnState;
use crate::dispatch_external::ExternalEngineKind;
use crate::external_stream::{encode_interrupt_request, encode_user_message};

/// A steer that reached the turn after the engine's stdin closed. It is
/// already persisted (by the steer path) and is acknowledged once queued.
struct DeferredSteer {
    id: MessageId,
    content: String,
    acknowledgment: tokio::sync::oneshot::Sender<bool>,
}

/// What a forced delivery needs from the engine loop.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Forced {
    /// The running process took it.
    Sent,
    /// End the process: the follow-up turn delivers it.
    EndProcess,
}

pub(crate) struct EngineSteers {
    engine: ExternalEngineKind,
    pub waiting: WaitingSteers,
    deferred: Vec<DeferredSteer>,
    /// Written to Claude Code while these calls ran.
    held: Vec<(MessageId, HashSet<String>)>,
}

impl EngineSteers {
    pub fn new(engine: ExternalEngineKind, waiting: WaitingSteers) -> Self {
        Self { engine, waiting, deferred: Vec::new(), held: Vec::new() }
    }

    /// Persist `steer` and hand it to the engine, or defer it.
    pub async fn deliver(&mut self, turn: &mut TurnState, stdin: &mut Option<ChildStdin>, steer: SteerInput) {
        let (persisted_tx, persisted_rx) = tokio::sync::oneshot::channel();
        let _ = steer.persistence_request.send(persisted_tx);
        if !persisted_rx.await.unwrap_or(false) {
            self.waiting.remove(&[steer.id], false);
            let _ = steer.acknowledgment.send(false);
            return;
        }
        let mut line = encode_user_message(self.engine, &steer.content);
        // A person is waiting and Claude is only waiting too (a polling
        // loop, `sleep; tail`): stop that call so the message is
        // answered now. Real work (a build, tests) is never cut short;
        // the process and its background tasks survive either way.
        let interrupt = steer.interrupt && self.engine == ExternalEngineKind::ClaudeCode && turn.only_waiting();
        if interrupt {
            line.insert_str(0, &encode_interrupt_request(&format!("mahcode-steer-{}", steer.id)));
        }
        if !write(stdin, &line).await {
            // Stdin already closed (final result seen, or an engine that
            // reads one prompt): run it in a fresh turn once this process
            // exits; later steers queue behind it instead of replacing it.
            if self.engine == ExternalEngineKind::Codex && turn.conversation_id.is_some() {
                self.waiting.allow_force(steer.id);
            }
            crate::telegram::answers::defer(steer.id);
            self.deferred.push(DeferredSteer { id: steer.id, content: steer.content, acknowledgment: steer.acknowledgment });
            return;
        }
        if interrupt {
            turn.note_interrupt_sent();
        }
        tracing::info!(session_id = %turn.session_id, "external engine steer forwarded to running process");
        turn.note_prompt_sent();
        if self.engine == ExternalEngineKind::ClaudeCode && !interrupt && !turn.open_calls.is_empty() {
            self.held.push((steer.id, turn.open_calls.clone()));
            self.waiting.allow_force(steer.id);
        } else {
            self.waiting.remove(&[steer.id], true);
        }
        let _ = steer.acknowledgment.send(true);
    }

    /// Claude Code takes what it holds once those calls have returned.
    pub fn release_taken(&mut self, turn: &TurnState) {
        let mut taken = Vec::new();
        self.held.retain(|(id, calls)| {
            let waiting = calls.iter().any(|call| turn.open_calls.contains(call));
            if !waiting {
                taken.push(*id);
            }
            waiting
        });
        if !taken.is_empty() {
            self.waiting.remove(&taken, true);
        }
    }

    /// Deliver the waiting messages now.
    pub async fn force(&mut self, turn: &mut TurnState, stdin: &mut Option<ChildStdin>) -> Forced {
        if self.engine == ExternalEngineKind::Codex {
            return Forced::EndProcess;
        }
        let held: Vec<MessageId> = self.held.drain(..).map(|(id, _)| id).collect();
        let request = held.first().map(|id| encode_interrupt_request(&format!("mahcode-force-{id}")));
        let sent = match request {
            Some(request) => write(stdin, &request).await,
            None => false,
        };
        if sent {
            turn.cut_calls.extend(turn.open_calls.iter().cloned());
            turn.note_interrupt_sent();
        }
        // Anything else still flagged has nothing to interrupt.
        let rest: Vec<MessageId> = self.waiting.list().iter().filter(|m| m.forcing).map(|m| m.id).collect();
        self.waiting.remove(&held, true);
        self.waiting.remove(&rest, false);
        Forced::Sent
    }

    /// The turn was stopped: nothing is delivered.
    pub fn discard(&mut self) {
        let dropped: Vec<MessageId> = self.deferred.iter().map(|steer| steer.id).collect();
        crate::telegram::answers::resume(&dropped);
        self.deferred.clear();
        self.held.clear();
        self.waiting.clear();
    }

    /// The process is gone: run the deferred steers, in arrival order, as ONE
    /// follow-up engine turn.
    ///
    /// The steers are already in the transcript, so this deliberately bypasses
    /// `dispatch_turn_with_message_id`: its `insert_message_once` reports an
    /// already-persisted id as `AlreadyPresent`, which leaves no new input and
    /// returns without running a turn (the steer would be dropped), while passing
    /// no id would insert a duplicate user row. Instead the follow-up takes a
    /// turn-queue ticket (so a stop in between discards it), waits for the
    /// session turn lock held by the current turn, and starts the engine
    /// directly with the joined text; nothing is inserted into the transcript.
    pub fn finish(self, state: AppState, session_id: SessionId, model: Option<String>, bin: std::path::PathBuf) {
        let Self { engine, waiting, deferred, .. } = self;
        let ids: Vec<MessageId> = deferred.iter().map(|s| s.id).collect();
        waiting.remove(&ids, true);
        waiting.clear();
        if deferred.is_empty() {
            return;
        }
        let content = deferred.iter().map(|s| s.content.as_str()).collect::<Vec<_>>().join("\n\n");
        for steer in deferred {
            let _ = steer.acknowledgment.send(true);
        }
        let ticket = crate::turn_queue::QueuedTurn::enter(&state.db, session_id);
        tokio::spawn(async move {
            let lock = state.db.turn_lock(session_id);
            let _guard = lock.lock().await;
            let current = ticket.is_current();
            drop(ticket);
            crate::telegram::answers::resume(&ids);
            if !current {
                tracing::info!(%session_id, "deferred steers discarded: the session was stopped");
                return;
            }
            let Some((record, workspace_root)) = session_workspace(&state, session_id) else {
                tracing::warn!(%session_id, "deferred steers dropped: session or project missing");
                return;
            };
            for id in &ids {
                let _ = state.db.bump_message_after_latest(&session_id, id);
            }
            mark_steers_synced(&state, session_id, engine, &ids);
            Box::pin(crate::dispatch_external::run_external_turn(state, session_id, record, workspace_root, content, model, engine, bin, Default::default())).await;
        });
    }
}

async fn write(stdin: &mut Option<ChildStdin>, line: &str) -> bool {
    match stdin.as_mut() {
        Some(pipe) => pipe.write_all(line.as_bytes()).await.is_ok() && pipe.flush().await.is_ok(),
        None => false,
    }
}

fn session_workspace(state: &AppState, session_id: SessionId) -> Option<(SessionRecord, std::path::PathBuf)> {
    let record = state.db.get_session(&session_id).ok()??;
    let project = state.db.get_project_by_id(&record.project_id).ok()??;
    let workspace = crate::routes_git::resolve_session_workspace(&project, &record);
    Some((record, workspace))
}

/// The steers travel as the follow-up's prompt, so the resume catch-up
/// (messages newer than the sync point) must not replay them as well.
fn mark_steers_synced(
    state: &AppState,
    session_id: SessionId,
    engine: ExternalEngineKind,
    ids: &[MessageId],
) {
    let Ok(messages) = state.db.list_messages(&session_id) else { return };
    if let Some(newest) = messages.iter().filter(|m| ids.contains(&m.id)).map(|m| m.created_at).max() {
        let _ = state.db.touch_engine_sync(&session_id, engine.key(), newest);
    }
}
