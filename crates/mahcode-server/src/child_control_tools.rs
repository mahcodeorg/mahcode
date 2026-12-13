//! Manager-facing tools for inspecting and controlling descendant sessions.
//!
//! The registry enforces child identity checks and shares live-control state.

use std::sync::Arc;

use mahcode_agent::child_control::{ChildInspectionMessage, ChildInspectionTruncation};
use mahcode_agent::{
    ChildControlHandle, ChildControlRegistry, MAX_CHILD_INSPECTION_MESSAGES, Message, MessageId,
    SteerInput,
};
use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError};
use mahcode_core::{SessionId, ToolResult};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::Database;

const DEFAULT_MESSAGE_LIMIT: usize = 20;
const MAX_ERROR_CHILD_IDS: usize = 10;
const MAX_INSPECTION_OUTPUT_BYTES: usize = 64 * 1024;
const INSPECTION_TRUNCATION_MARKER: &str = "…[truncated]";

/// Build the child-control tool surface for a session manager.
pub fn child_control_tools(
    registry: ChildControlRegistry,
    db: Arc<Database>,
) -> Vec<Arc<dyn AsyncTool>> {
    build_child_control_tools(registry, db, std::time::Duration::from_secs(60))
}

#[cfg(test)]
pub(crate) fn child_control_tools_with_acknowledgment_timeout(
    registry: ChildControlRegistry,
    db: Arc<Database>,
    timeout: std::time::Duration,
) -> Vec<Arc<dyn AsyncTool>> {
    build_child_control_tools(registry, db, timeout)
}

fn build_child_control_tools(
    registry: ChildControlRegistry,
    db: Arc<Database>,
    acknowledgment_timeout: std::time::Duration,
) -> Vec<Arc<dyn AsyncTool>> {
    [
        "child_sessions",
        "inspect_latest_messages",
        "steer_child",
        "interrupt_child",
        "cancel_child",
        "resume_child",
    ]
    .into_iter()
    .map(|name| {
        Arc::new(ChildControlTool {
            name,
            registry: registry.clone(),
            db: Arc::clone(&db),
            acknowledgment_timeout,
        }) as Arc<dyn AsyncTool>
    })
    .collect()
}

struct ChildControlTool {
    name: &'static str,
    registry: ChildControlRegistry,
    db: Arc<Database>,
    acknowledgment_timeout: std::time::Duration,
}

#[derive(Deserialize)]
struct SessionArgs {
    session_id: String,
}

#[derive(Deserialize)]
struct InspectArgs {
    session_id: String,
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Deserialize)]
struct MessageArgs {
    session_id: String,
    message: String,
}

impl ChildControlTool {
    fn schema(&self) -> Value {
        let session = json!({
            "type": "string",
            "description": "The exact full child_session_id returned by spawn_agent or session_id from child_sessions; do not guess or combine IDs.",
        });
        let mut properties = serde_json::Map::from_iter([("session_id".into(), session)]);
        let mut required = Vec::new();
        if self.name != "child_sessions" {
            required.push("session_id");
        }
        if matches!(self.name, "inspect_latest_messages") {
            properties.insert(
                "limit".into(),
                json!({
                    "type": "integer",
                    "minimum": 1,
                    "maximum": MAX_CHILD_INSPECTION_MESSAGES,
                    "default": DEFAULT_MESSAGE_LIMIT,
                    "description": "Number of latest messages to inspect. If any returned message has `_truncated: true` or truncation metadata, retry with limit 1 to retrieve that message with the largest available share of the 64 KiB output budget.",
                }),
            );
        }
        if matches!(
            self.name,
            "steer_child" | "interrupt_child" | "resume_child"
        ) {
            properties.insert("message".into(), json!({"type":"string", "minLength":1}));
            required.push("message");
        }
        json!({"type":"object", "properties":properties, "required":required})
    }

    fn parse_session_id(&self, value: &str) -> Result<SessionId, ToolError> {
        value
            .parse()
            .map_err(|_| ToolError::InvalidArguments(format!("invalid child session_id '{value}'")))
    }

    fn authorized_handle(
        &self,
        caller: SessionId,
        child_id: SessionId,
    ) -> Result<ChildControlHandle, ToolError> {
        self.registry
            .get_authorized(caller, child_id)
            .map_err(|error| {
                let unavailable = format!("child session {child_id} is not available");
                if error == unavailable {
                    let available = match self.registry.list_authorized(caller) {
                        Ok(candidates) if candidates.is_empty() => {
                            "No live child session IDs are available to this caller.".to_string()
                        }
                        Ok(candidates) => {
                            let ids = candidates
                                .iter()
                                .take(MAX_ERROR_CHILD_IDS)
                                .map(|handle| handle.child_session_id().to_string())
                                .collect::<Vec<_>>();
                            format!("Available child session IDs: {}.", ids.join(", "))
                        }
                        Err(_) => "The child session list is temporarily unavailable.".to_string(),
                    };
                    ToolError::ExecutionFailed(format!(
                        "{error}. {available} Call child_sessions for the full list and use an exact session_id."
                    ))
                } else {
                    ToolError::ExecutionFailed(error)
                }
            })
    }

    async fn execute_inner(&self, caller: SessionId, params: Value) -> Result<String, ToolError> {
        match self.name {
            "child_sessions" => self.list_children(caller),
            "inspect_latest_messages" => {
                let args: InspectArgs = parse_args(params)?;
                let id = self.parse_session_id(&args.session_id)?;
                let handle = self.authorized_handle(caller, id)?;
                let limit = args.limit.unwrap_or(DEFAULT_MESSAGE_LIMIT);
                let messages = handle
                    .latest_messages_bounded(limit, MAX_INSPECTION_OUTPUT_BYTES)
                    .map_err(ToolError::InvalidArguments)?;
                serialize_inspection_messages(&messages)
            }
            "steer_child" => {
                let args: MessageArgs = parse_args(params)?;
                let id = self.parse_session_id(&args.session_id)?;
                let message = validate_message(args.message)?;
                let handle = self.authorized_handle(caller, id)?;
                self.steer(handle, id, message).await
            }
            "interrupt_child" => {
                let args: MessageArgs = parse_args(params)?;
                let id = self.parse_session_id(&args.session_id)?;
                let message = validate_message(args.message)?;
                let handle = self.authorized_handle(caller, id)?;
                self.interrupt(handle, id, message).await
            }
            "cancel_child" => {
                let args: SessionArgs = parse_args(params)?;
                let id = self.parse_session_id(&args.session_id)?;
                let handle = self.authorized_handle(caller, id)?;
                let accepted = handle.cancel().await.accepted();
                Ok(json!({"session_id":id.to_string(),"accepted":accepted,"state":format!("{:?}",handle.state()).to_lowercase()}).to_string())
            }
            "resume_child" => {
                let args: MessageArgs = parse_args(params)?;
                let id = self.parse_session_id(&args.session_id)?;
                let message = validate_message(args.message)?;
                let handle = self.authorized_handle(caller, id)?;
                let accepted = self
                    .control_with_input(handle, id, message, false, true)
                    .await?;
                Ok(accepted)
            }
            _ => Err(ToolError::ExecutionFailed(
                "unknown child control tool".into(),
            )),
        }
    }

    fn list_children(&self, caller: SessionId) -> Result<String, ToolError> {
        let handles = self
            .registry
            .list_authorized(caller)
            .map_err(ToolError::ExecutionFailed)?;
        let children = handles
            .iter()
            .map(|handle| {
                let record = self
                    .db
                    .get_session(&handle.child_session_id())
                    .ok()
                    .flatten();
                json!({
                    "session_id":handle.child_session_id().to_string(),
                    "parent_session_id":handle.parent_session_id().to_string(),
                    "agent":record.as_ref().map(|record| record.agent.clone()),
                    "title":record.as_ref().and_then(|record| record.title.clone()),
                    "state":format!("{:?}",handle.state()).to_lowercase(),
                })
            })
            .collect::<Vec<_>>();
        serde_json::to_string(&children).map_err(|error| {
            ToolError::ExecutionFailed(format!("could not serialize child sessions: {error}"))
        })
    }

    async fn steer(
        &self,
        handle: ChildControlHandle,
        child_id: SessionId,
        content: String,
    ) -> Result<String, ToolError> {
        let message_id = MessageId::new();
        let (persist_request_tx, persist_request_rx) = tokio::sync::oneshot::channel();
        let (acknowledgment_tx, acknowledgment_rx) = tokio::sync::oneshot::channel();
        let input = SteerInput {
            id: message_id,
            content: content.clone(),
            skill_context: String::new(),
            persistence_request: persist_request_tx,
            acknowledgment: acknowledgment_tx,
            interrupt: false,
        };
        let accepted = handle.steer(input).await.accepted();
        if !accepted {
            return Ok(control_result(child_id, message_id, "rejected"));
        }
        let db = Arc::clone(&self.db);
        tokio::spawn(async move {
            if let Ok(persist_tx) = persist_request_rx.await {
                let mut message = Message::user(child_id, content);
                message.id = message_id;
                let persisted = db.insert_message_once(&message).is_ok();
                let _ = persist_tx.send(persisted);
            }
        });
        let status =
            match tokio::time::timeout(self.acknowledgment_timeout, acknowledgment_rx).await {
                Ok(Ok(true)) => "applied",
                Ok(Ok(false)) | Ok(Err(_)) => "rejected",
                Err(_) => "pending",
            };
        Ok(control_result(child_id, message_id, status))
    }

    async fn interrupt(
        &self,
        handle: ChildControlHandle,
        child_id: SessionId,
        content: String,
    ) -> Result<String, ToolError> {
        self.control_with_input(handle, child_id, content, true, false)
            .await
    }

    async fn control_with_input(
        &self,
        handle: ChildControlHandle,
        child_id: SessionId,
        content: String,
        interrupt: bool,
        resume: bool,
    ) -> Result<String, ToolError> {
        let message_id = MessageId::new();
        let (persist_request_tx, persist_request_rx) = tokio::sync::oneshot::channel();
        let (acknowledgment_tx, acknowledgment_rx) = tokio::sync::oneshot::channel();
        let input = SteerInput {
            id: message_id,
            content: content.clone(),
            skill_context: String::new(),
            persistence_request: persist_request_tx,
            acknowledgment: acknowledgment_tx,
            interrupt: false,
        };
        let db = Arc::clone(&self.db);
        tokio::spawn(async move {
            if let Ok(persist_tx) = persist_request_rx.await {
                let mut message = Message::user(child_id, content);
                message.id = message_id;
                let persisted = if resume {
                    db.insert_child_resume_message_once(&message).is_ok()
                } else {
                    db.insert_message_once(&message).is_ok()
                };
                let _ = persist_tx.send(persisted);
            }
        });
        let accepted = if interrupt {
            handle.interrupt_and_inject_input(input).await.accepted()
        } else {
            handle.resume_input(input).await.accepted()
        };
        if !accepted {
            return Ok(control_result(child_id, message_id, "rejected"));
        }
        let status =
            match tokio::time::timeout(self.acknowledgment_timeout, acknowledgment_rx).await {
                Ok(Ok(true)) => "applied",
                Ok(Ok(false)) | Ok(Err(_)) => "rejected",
                Err(_) => "pending",
            };
        Ok(control_result(child_id, message_id, status))
    }
}

fn control_result(child_id: SessionId, message_id: MessageId, status: &str) -> String {
    let accepted = status != "rejected";
    json!({
        "session_id": child_id.to_string(),
        "message_id": message_id.to_string(),
        "accepted": accepted,
        "status": status,
    })
    .to_string()
}

/// Keep the inspection response bounded even when a child emits huge content,
/// reasoning traces, tool arguments, or tool results. The messages array itself
/// remains intact so the requested latest-N window and its chronology survive.
fn serialize_inspection_messages(messages: &[ChildInspectionMessage]) -> Result<String, ToolError> {
    let mut value = serde_json::to_value(messages).map_err(|error| {
        ToolError::ExecutionFailed(format!("could not serialize child messages: {error}"))
    })?;
    // A long final assistant response can be tens of KiB by itself. Start near
    // the complete response budget; reduce this if the requested message window
    // would exceed the 64 KiB total.
    let mut string_limit = 48 * 1024;
    let mut collection_limit = 64;

    loop {
        let mut candidate = value.clone();
        bound_inspection_value(&mut candidate, string_limit, collection_limit, true);
        if let Some(items) = candidate.as_array_mut() {
            for item in items {
                if let Some(message) = item.as_object_mut() {
                    message.insert("_truncated".into(), Value::Bool(true));
                }
            }
        }
        let encoded = serde_json::to_string(&candidate).map_err(|error| {
            ToolError::ExecutionFailed(format!("could not serialize child messages: {error}"))
        })?;
        if encoded.len() <= MAX_INSPECTION_OUTPUT_BYTES {
            // Avoid adding a marker to untouched messages. Re-serialize with
            // per-message markers only where a field was actually shortened.
            let mut marked = value.clone();
            let mut flags = Vec::new();
            bound_inspection_value_with_flags(
                &mut marked,
                string_limit,
                collection_limit,
                &mut flags,
            );
            if let Some(items) = marked.as_array_mut() {
                for (item, truncated) in items.iter_mut().zip(flags) {
                    if truncated {
                        if let Some(message) = item.as_object_mut() {
                            message.insert("_truncated".into(), Value::Bool(true));
                        }
                    }
                }
            }
            return serde_json::to_string(&marked).map_err(|error| {
                ToolError::ExecutionFailed(format!("could not serialize child messages: {error}"))
            });
        }

        if string_limit > 128 {
            string_limit /= 2;
        } else if collection_limit > 1 {
            collection_limit /= 2;
        } else {
            // A latest-N transcript has a small fixed per-message envelope;
            // this last-resort projection guarantees the byte contract.
            value = minimal_inspection_messages(messages);
            return serde_json::to_string(&value).map_err(|error| {
                ToolError::ExecutionFailed(format!("could not serialize child messages: {error}"))
            });
        }
    }
}

fn minimal_inspection_messages(messages: &[ChildInspectionMessage]) -> Value {
    Value::Array(
        messages
            .iter()
            .map(|entry| {
                let message = &entry.message;
                let mut truncation =
                    entry
                        .truncation
                        .clone()
                        .unwrap_or(ChildInspectionTruncation {
                            omitted_entries: 0,
                            omitted_fields: 0,
                            omitted_text_chars: 0,
                        });
                truncation.omitted_entries += message.tool_calls.len() + message.tool_results.len();
                truncation.omitted_fields += usize::from(!message.content.is_empty());
                truncation.omitted_text_chars += message.content.chars().count();
                truncation.omitted_fields += usize::from(message.thinking.is_some());
                let mut item = json!({
                    "id": message.id,
                    "session_id": message.session_id,
                    "role": message.role,
                    "content": INSPECTION_TRUNCATION_MARKER,
                    "tool_calls": [],
                    "tool_results": [],
                    "thinking": null,
                    "token_usage": message.token_usage,
                    "created_at": message.created_at,
                    "_truncated": true,
                });
                if let Some(object) = item.as_object_mut() {
                    object.insert("truncation".into(), json!(truncation));
                }
                item
            })
            .collect(),
    )
}

fn bound_inspection_value(
    value: &mut Value,
    string_limit: usize,
    collection_limit: usize,
    root_messages: bool,
) {
    let mut flags = Vec::new();
    bound_inspection_value_with_flags_and_root(
        value,
        string_limit,
        collection_limit,
        &mut flags,
        root_messages,
        false,
    );
}

fn bound_inspection_value_with_flags(
    value: &mut Value,
    string_limit: usize,
    collection_limit: usize,
    flags: &mut Vec<bool>,
) {
    bound_inspection_value_with_flags_and_root(
        value,
        string_limit,
        collection_limit,
        flags,
        true,
        false,
    );
}

fn bound_inspection_value_with_flags_and_root(
    value: &mut Value,
    string_limit: usize,
    collection_limit: usize,
    flags: &mut Vec<bool>,
    root_messages: bool,
    preserve_message: bool,
) {
    match value {
        Value::String(text) if text.len() > string_limit => {
            truncate_json_string(text, string_limit);
        }
        Value::Array(items) => {
            let preserve_all = root_messages;
            if !preserve_all && items.len() > collection_limit {
                items.truncate(collection_limit);
                items.push(json!({"_truncated":INSPECTION_TRUNCATION_MARKER}));
            }
            for item in items {
                bound_inspection_value_with_flags_and_root(
                    item,
                    string_limit,
                    collection_limit,
                    flags,
                    false,
                    root_messages,
                );
            }
        }
        Value::Object(object) => {
            if !preserve_message && object.len() > collection_limit {
                let keep = collection_limit.saturating_sub(1);
                let keys = object.keys().take(keep).cloned().collect::<Vec<_>>();
                object.retain(|key, _| keys.contains(key));
                object.insert(
                    "_truncated".into(),
                    Value::String(INSPECTION_TRUNCATION_MARKER.into()),
                );
            }
            for child in object.values_mut() {
                bound_inspection_value_with_flags_and_root(
                    child,
                    string_limit,
                    collection_limit,
                    flags,
                    false,
                    false,
                );
            }
        }
        _ => {}
    }
    if root_messages && let Some(items) = value.as_array() {
        flags.extend(items.iter().map(message_has_truncation_marker));
    }
}

fn message_has_truncation_marker(value: &Value) -> bool {
    value.get("_truncated").is_some()
        || match value {
            Value::String(text) => text.ends_with(INSPECTION_TRUNCATION_MARKER),
            Value::Array(items) => items.iter().any(message_has_truncation_marker),
            Value::Object(object) => object.values().any(message_has_truncation_marker),
            _ => false,
        }
}

fn truncate_json_string(text: &mut String, limit: usize) {
    let available = limit.saturating_sub(INSPECTION_TRUNCATION_MARKER.len());
    let mut boundary = available.min(text.len());
    while !text.is_char_boundary(boundary) {
        boundary -= 1;
    }
    text.truncate(boundary);
    text.push_str(INSPECTION_TRUNCATION_MARKER);
}

impl AsyncTool for ChildControlTool {
    fn name(&self) -> &str {
        self.name
    }

    fn description(&self) -> &str {
        match self.name {
            "child_sessions" => {
                "List child sessions in your authorized descendant tree, including their exact session IDs for inspection and control."
            }
            "inspect_latest_messages" => {
                "Inspect the latest messages from an authorized child session. If a returned message has `_truncated: true` or truncation metadata, retry with limit 1; the focused result may include the full long message. Check the child state before deciding whether to wait, summarize, or resume."
            }
            "steer_child" => "Queue a message for an active child at its next safe turn boundary.",
            "interrupt_child" => {
                "Interrupt an active child turn and continue the same child session with a message."
            }
            "cancel_child" => {
                "Cancel an active child session while preserving it for later inspection or resume."
            }
            "resume_child" => {
                "Resume a stopped child session using its existing session ID and history."
            }
            _ => "Child session control tool.",
        }
    }

    fn parameters_schema(&self) -> Value {
        self.schema()
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        params: Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            let output = self.execute_inner(ctx.session_id, params).await?;
            Ok(ToolResult {
                call_id: call_id.to_string(),
                output,
                is_error: false,
                images: Vec::new(),
            })
        })
    }
}

fn parse_args<T: for<'de> Deserialize<'de>>(value: Value) -> Result<T, ToolError> {
    serde_json::from_value(value).map_err(|error| {
        ToolError::InvalidArguments(format!("invalid child control arguments: {error}"))
    })
}

fn validate_message(message: String) -> Result<String, ToolError> {
    let message = message.trim().to_string();
    if message.is_empty() || message.len() > 32_000 {
        return Err(ToolError::InvalidArguments(
            "message must contain 1 to 32000 bytes".into(),
        ));
    }
    Ok(message)
}
