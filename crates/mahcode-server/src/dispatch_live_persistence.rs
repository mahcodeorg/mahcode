//! Persist completed runner messages while a parent turn remains active.
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use mahcode_core::{Message, MessageId, Role, SessionId};

use crate::db::{Database, ToolCallRecord};
use crate::error::ServerError;

type CheckpointPersister = Arc<dyn Fn(&[Message]) -> Result<(), String> + Send + Sync>;

#[derive(Default)]
struct State {
    messages: Vec<Message>,
    saved_messages: HashSet<MessageId>,
    saved_calls: HashSet<String>,
    completed_calls: HashSet<String>,
    calls: HashMap<String, ToolCallRecord>,
    next_index: usize,
}

pub(super) struct LivePersistence {
    db: Arc<Database>,
    session_id: SessionId,
    state: Arc<Mutex<State>>,
}

impl LivePersistence {
    pub(super) fn new(db: Arc<Database>, session_id: SessionId) -> Self {
        Self {
            db,
            session_id,
            state: Arc::new(Mutex::new(State::default())),
        }
    }

    pub(super) fn observer(&self) -> Arc<dyn Fn(&Message) + Send + Sync> {
        let db = Arc::clone(&self.db);
        let session_id = self.session_id;
        let state = Arc::clone(&self.state);
        Arc::new(move |message| {
            let mut state = state.lock().expect("live persistence lock poisoned");
            state.messages.push(message.clone());
            if let Err(error) = persist(&db, session_id, &mut state) {
                tracing::error!(%error, %session_id, "failed to persist live turn; will retry");
            }
        })
    }

    pub(super) fn checkpoint_persister(
        &self,
    ) -> CheckpointPersister {
        let db = Arc::clone(&self.db);
        Arc::new(move |messages| {
            db.insert_checkpoint_messages(messages)
                .map_err(|error| error.to_string())
        })
    }

    pub(super) fn finish(&self, messages: &[Message]) -> Result<(), ServerError> {
        let mut state = self.state.lock().expect("live persistence lock poisoned");
        state.messages = messages.to_vec();
        persist(&self.db, self.session_id, &mut state)
    }
}

fn persist(db: &Database, session_id: SessionId, state: &mut State) -> Result<(), ServerError> {
    // Calls are scoped by the assistant message ID: providers may reuse call IDs.
    while state.next_index < state.messages.len() {
        let message = state.messages[state.next_index].clone();
        match message.role {
            Role::Assistant => {
                if !state.saved_messages.contains(&message.id) {
                    db.insert_message_once(&message)?;
                    state.saved_messages.insert(message.id);
                }
                for call in &message.tool_calls {
                    let record = ToolCallRecord {
                        id: format!("{}:{}", message.id, call.id),
                        session_id,
                        message_id: Some(message.id),
                        tool_name: call.name.clone(),
                        arguments: call.arguments.clone(),
                        result: None,
                        is_error: false,
                        duration_ms: None,
                        created_at: message.created_at,
                    };
                    if !state.saved_calls.contains(&record.id) {
                        db.insert_tool_call(&record)?;
                        state.saved_calls.insert(record.id.clone());
                    }
                    state.calls.insert(call.id.clone(), record);
                }
            }
            Role::Tool => {
                if !state.saved_messages.contains(&message.id) {
                    db.insert_message_once(&message)?;
                    state.saved_messages.insert(message.id);
                }
                for result in &message.tool_results {
                    if let Some(record) = state.calls.get(&result.call_id)
                        && !state.completed_calls.contains(&record.id)
                    {
                        let mut record = record.clone();
                        record.result = Some(result.output.clone());
                        record.is_error = result.is_error;
                        db.insert_tool_call(&record)?;
                        state.completed_calls.insert(record.id);
                    }
                }
            }
            // User input and steering are persisted before acknowledgment.
            Role::User | Role::System => {}
        }
        state.next_index += 1;
    }
    Ok(())
}
