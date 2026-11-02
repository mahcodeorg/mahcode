//! Server-side agent turn dispatcher.
//!
//! [`dispatch_turn`] bridges a client [`SendMessage`](crate::ws::ClientCommand)
//! to a full agent turn executed by [`SessionRunner`](mahcode_agent::SessionRunner):
//! it persists the user message, resolves an LLM provider strictly from config
//! (an explicit provider instance, a WireLLM gateway, an explicit OpenAI-compatible
//! config, or the built-in echo fallback — no ambient vendor API-key scanning),
//! assembles the conversation context from the SQLite transcript, runs the turn
//! while streaming lifecycle events to the event bus, and writes every assistant
//! message and tool invocation back to the database.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use chrono::Utc;
use futures_util::StreamExt;
use mahcode_agent::{
    AgentRegistry, AgentTool, SkillRegistry, SkillTool, SubagentTool,
    context::{ContextAssembler, ContextConfig},
    error::AgentError,
    instruction_files,
    runner::{CancellationToken, RunnerConfig, SessionRunner},
    system_prompts::manager_system_prompt,
};
use mahcode_core::{
    EventBus, Message, MessageId, QuestionOption as EventQuestionOption, Role, Session, SessionId,
    SessionStatus, SystemEvent, ToolCall, tool::ToolRegistry,
};
use mahcode_provider::{CompletionRequest, StreamChunk};
use mahcode_tools::question::{QuestionArgs, QuestionOption};
use mahcode_tools::{
    edit::EditTool, glob::GlobTool, grep::GrepTool, patch::PatchTool, question::QuestionTool,
    read::ReadTool, shell::ShellTool, todo::TodoTool, write::WriteTool,
};
use uuid::Uuid;

use crate::AppState;
use crate::db::{Database, ProjectRecord, SessionRecord, ToolCallRecord};
use crate::error::ServerError;
use crate::web_tools::{WebCrawlTool, WebFetchTool, WebScreenshotTool, WebSearchTool};

#[cfg(test)]
use crate::dispatch_provider::resolve_provider;
pub(crate) use crate::dispatch_provider::resolve_provider_for_model;

#[path = "dispatch_live_persistence.rs"]
mod live_persistence;

// ---------------------------------------------------------------------------
// dispatch_turn
// ---------------------------------------------------------------------------

/// Execute one agent turn triggered by a client `SendMessage` command.
///
/// The full lifecycle:
///
/// 1. Load the session and its owning project (the workspace root).
/// 2. Snapshot message history, then persist the user message.
/// 3. Mark the session `Running` and emit [`SystemEvent::SessionStatusChanged`].
/// 4. Register a [`CancellationToken`] in [`AppState::active_cancellations`] so
///    the turn (or the WebSocket `cancel` command) can abort it.
/// 5. Set up the OpenCode-equivalent tool registry and resolve the provider.
/// 6. Assemble context from the message history and run
///    [`SessionRunner::run_turn`]. The runner streams `ThinkingDelta`,
///    `TokenDelta`, `ToolStarted`, and `ToolCompleted` events to the event bus,
///    which the WebSocket multiplexer forwards to subscribed clients.
/// 7. Persist every generated assistant message and tool call, mark the session
///    `Idle` (or `Faulted` on failure), emit the status change, and release the
///    cancellation token.
///
/// Resolve a requested/default model against the explicit configuration
/// registry and return the bare model name expected by the provider.
pub(crate) fn resolve_configured_model(
    state: &AppState,
    requested: Option<&str>,
) -> Result<String, ServerError> {
    let id = requested
        .or(state.default_model.as_deref())
        .ok_or_else(|| {
            ServerError::BadRequest(
                "no model configured; add a model under [models] or pass a configured model ID"
                    .to_string(),
            )
        })?;
    if !state.model_is_available(id) {
        return Err(ServerError::BadRequest(format!(
            "model '{id}' is not configured"
        )));
    }
    let (_, model_id) = id.split_once('/').ok_or_else(|| {
        ServerError::BadRequest(format!(
            "configured model ID '{id}' must be provider/model-id"
        ))
    })?;
    if model_id.is_empty() {
        return Err(ServerError::BadRequest(format!(
            "configured model ID '{id}' has no model name"
        )));
    }
    Ok(id.to_string())
}

/// Returns the id of a default project to attach lazily-created sessions to.
///
/// Prefers the most recent existing project; when none exist, creates one for
/// the current working directory so a session can always be persisted.
fn default_project_id(db: &Database) -> Result<String, ServerError> {
    let projects = db.list_projects()?;
    if let Some(project) = projects.into_iter().last() {
        return Ok(project.id);
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let name = cwd
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("mahcode-project")
        .to_string();
    let project = ProjectRecord {
        id: Uuid::new_v4().to_string(),
        path: cwd.to_string_lossy().to_string(),
        name,
        created_at: Utc::now(),
    };
    db.insert_project(&project)?;
    Ok(project.id)
}

/// Provisional title for a lazily created session: the first 50 characters of
/// the user prompt, trimmed.
fn provisional_title(user_content: &str) -> String {
    user_content
        .chars()
        .take(50)
        .collect::<String>()
        .trim()
        .to_string()
}

/// Load `session_id`, creating it (and a default project if the store is
/// empty) on first reference. Returns the session record and whether it was
/// just created lazily. The provisional title is derived from `user_content`.
pub(crate) fn load_or_create_session(
    state: &AppState,
    session_id: SessionId,
    user_content: &str,
) -> Result<(SessionRecord, bool), ServerError> {
    match state.db.get_session(&session_id) {
        Ok(Some(record)) => Ok((record, false)),
        Ok(None) => {
            let project_id = default_project_id(&state.db)?;
            let now = Utc::now();
            let title = provisional_title(user_content);
            let session = Session {
                id: session_id,
                project_id: project_id.clone(),
                parent_session_id: None,
                agent: "Code".to_string(),
                title: Some(title.clone()),
                status: SessionStatus::Running,
                messages: Vec::new(),
                created_at: now,
                updated_at: now,
            };
            state.db.insert_session(&session)?;
            let _ = state
                .event_bus
                .publish(SystemEvent::SessionCreated { session_id });
            let record = state
                .db
                .get_session(&session_id)?
                .expect("newly inserted session must be readable");
            Ok((record, true))
        }
        Err(error) => Err(error),
    }
}

/// Execute one agent turn triggered by a client `SendMessage` command.
///
/// `model` is an optional client-supplied configured ID (from
/// [`ClientCommand::SendMessage`]). When `None`, only the explicitly configured
/// `default_model` can be used. The provider-facing name comes from the
/// configured ID after its provider prefix.
pub async fn dispatch_turn(
    state: AppState,
    session_id: SessionId,
    user_content: String,
    model: Option<String>,
) {
    dispatch_turn_with_message_id(state, session_id, user_content, model, None, None).await;
}

/// Dispatch a websocket message, acknowledging a supplied stable ID only after persistence.
pub async fn dispatch_turn_with_message_id(
    state: AppState,
    session_id: SessionId,
    user_content: String,
    model: Option<String>,
    message_id: Option<MessageId>,
    ack_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
) {
    dispatch_turn_with_messages(
        state,
        session_id,
        vec![(user_content, message_id)],
        model,
        ack_tx,
        None,
    )
    .await;
}

/// Dispatch a group of distinct user messages as one runner turn.
pub async fn dispatch_turn_with_messages(
    state: AppState,
    session_id: SessionId,
    messages: Vec<(String, Option<MessageId>)>,
    model: Option<String>,
    ack_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
    batch_id: Option<MessageId>,
) {
    let lock = state.db.turn_lock(session_id);
    let _guard = lock.lock().await;
    dispatch_turn_locked(state, session_id, messages, model, ack_tx, batch_id).await;
}

pub(crate) async fn dispatch_turn_locked(
    state: AppState,
    session_id: SessionId,
    messages: Vec<(String, Option<MessageId>)>,
    model: Option<String>,
    ack_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
    batch_id: Option<MessageId>,
) {
    let is_question_resume = messages.is_empty();
    let user_content = messages
        .first()
        .map(|(content, _)| content.clone())
        .unwrap_or_default();
    let skill_selection_input = messages
        .iter()
        .map(|(content, _)| content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    // --- 1. Load or lazily create the session --------------------------------
    let (session_record, is_lazy_created) =
        match load_or_create_session(&state, session_id, &user_content) {
            Ok((record, created)) => (record, created),
            Err(error) => {
                publish_error(
                    &state.event_bus,
                    session_id,
                    format!("failed to load session: {error}"),
                );
                return;
            }
        };

    if !is_question_resume {
        match state.db.pending_question_call(&session_id) {
            Ok(Some(record)) => {
                if let Ok(event) = event_from_pending_question(session_id, record) {
                    let _ = state.event_bus.publish(event);
                }
                publish_error(
                    &state.event_bus,
                    session_id,
                    "answer the outstanding question before sending another message".to_string(),
                );
                return;
            }
            Err(error) => {
                publish_error(
                    &state.event_bus,
                    session_id,
                    format!("failed to check for an outstanding question: {error}"),
                );
                return;
            }
            Ok(None) => {}
        }
    }

    // --- 2. Resolve the workspace root from the owning project --------------
    let project = match state.db.get_project_by_id(&session_record.project_id) {
        Ok(Some(project)) => project,
        Ok(None) => {
            publish_error(
                &state.event_bus,
                session_id,
                format!("project {} not found", session_record.project_id),
            );
            return;
        }
        Err(error) => {
            publish_error(
                &state.event_bus,
                session_id,
                format!("failed to load project: {error}"),
            );
            return;
        }
    };
    let workspace_root = PathBuf::from(&project.path);

    // --- 3. Snapshot history before the user message is appended ------------
    if let Err(error) = state.db.deliver_pending_subagent_results(&session_id) {
        publish_error(
            &state.event_bus,
            session_id,
            format!("failed to deliver background subagent reports: {error}"),
        );
        return;
    }
    let history: Vec<Message> = match load_session_history(&state.db, &session_id) {
        Ok(messages) => messages,
        Err(error) => {
            publish_error(
                &state.event_bus,
                session_id,
                format!("failed to read message history: {error}"),
            );
            return;
        }
    };

    let reaction_snapshot = match state.db.reaction_snapshot(&session_id) {
        Ok(reports) => reports
            .into_iter()
            .filter(|(_, message_id)| history.iter().any(|message| message.id == *message_id))
            .map(|(report_id, _)| report_id)
            .collect::<Vec<_>>(),
        Err(error) => {
            publish_error(
                &state.event_bus,
                session_id,
                format!("failed to check subagent reports: {error}"),
            );
            return;
        }
    };
    let current_title = session_record.title.as_deref().unwrap_or("").trim();
    let is_placeholder_title = current_title.eq_ignore_ascii_case("Interactive Session")
        || current_title.eq_ignore_ascii_case("New session");
    let needs_auto_title = is_lazy_created || is_placeholder_title;
    if is_placeholder_title {
        let prov = provisional_title(&user_content);
        if !prov.is_empty() {
            let _ = state.db.update_session_title(&session_id, Some(prov));
        }
    }

    // --- 4. Persist the user message ----------------------------------------
    let mut accepted_inputs = Vec::new();
    let mut accepted_ids = Vec::new();
    for (content, message_id) in messages {
        let mut user_message = Message::user(session_id, &content);
        let inserted = if let Some(message_id) = message_id {
            user_message.id = message_id;
            match state.db.insert_message_once(&user_message) {
                Ok(crate::db::MessageInsertResult::AlreadyPresent) => false,
                Ok(crate::db::MessageInsertResult::Inserted) => true,
                Err(error) => {
                    publish_error(
                        &state.event_bus,
                        session_id,
                        format!("failed to persist user message: {error}"),
                    );
                    return;
                }
            }
        } else {
            if let Err(error) = state.db.insert_message(&user_message) {
                publish_error(
                    &state.event_bus,
                    session_id,
                    format!("failed to persist user message: {error}"),
                );
                return;
            }
            true
        };
        if inserted {
            accepted_inputs.push(content);
        }
        if let Some(message_id) = message_id {
            accepted_ids.push(message_id);
        }
    }
    if let (Some(ack_tx), Some(batch_id)) = (&ack_tx, batch_id) {
        crate::ws::send_messages_accepted(ack_tx, batch_id);
    } else if let Some(ack_tx) = &ack_tx {
        for message_id in accepted_ids {
            crate::ws::send_message_accepted(ack_tx, message_id);
        }
    }
    if accepted_inputs.is_empty() && !is_question_resume {
        return;
    }

    // Keep the user's input in the transcript even when model configuration
    // is invalid. A later send then sees this unanswered message as part of
    // the conversation history.
    let selected_model_id = match resolve_configured_model(&state, model.as_deref()) {
        Ok(id) => id,
        Err(error) => {
            let _ = state
                .db
                .update_session_status(&session_id, SessionStatus::Faulted);
            let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
                session_id,
                status: SessionStatus::Faulted,
            });
            publish_error(&state.event_bus, session_id, error.to_string());
            return;
        }
    };

    // --- 5. Mark the session running ----------------------------------------
    if let Err(error) = state
        .db
        .update_session_status(&session_id, SessionStatus::Running)
    {
        publish_error(
            &state.event_bus,
            session_id,
            format!("failed to mark session running: {error}"),
        );
        return;
    }
    let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
        session_id,
        status: SessionStatus::Running,
    });

    // --- 6. Register a cancellation token -----------------------------------
    let cancel_token = CancellationToken::new();
    {
        let mut map = state
            .active_cancellations
            .write()
            .expect("cancellation map lock poisoned");
        map.insert(session_id, cancel_token.clone());
    }

    // --- 7. Tool registry ---------------------------------------------------
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(ReadTool));
    tools.register(Arc::new(WriteTool));
    tools.register(Arc::new(EditTool));
    tools.register(Arc::new(PatchTool));
    tools.register(Arc::new(ShellTool));
    tools.register(Arc::new(GlobTool));
    tools.register(Arc::new(GrepTool));
    tools.register(Arc::new(state.todo_tool_for_session(&session_id)));
    tools.register(Arc::new(QuestionTool));

    let (mcp_tools, mcp_statuses) = crate::mcp_client::discover_tools(&workspace_root).await;
    for tool in &mcp_tools {
        tools.register(Arc::clone(tool));
    }
    let mcp_status_tool = crate::mcp_client::status_tool(mcp_statuses);
    tools.register(Arc::clone(&mcp_status_tool));
    register_web_tools(&mut tools, Arc::clone(&state.web_provider));

    // Discover profiles through the priority registry; `agents` exposes only
    // metadata, while `spawn_agent` resolves and loads the selected profile.
    let registry = AgentRegistry::discover(&workspace_root, None);
    let skills = SkillRegistry::discover(&workspace_root);
    tools.register(Arc::new(AgentTool::new(&workspace_root, None)));
    tools.register(Arc::new(SkillTool::for_workspace(&workspace_root)));
    for tool in crate::child_control_tools::child_control_tools(
        state.child_controls.clone(),
        Arc::clone(&state.db),
    ) {
        tools.register(tool);
    }

    // --- 8. Provider + context assembler ------------------------------------
    let provider = resolve_provider_for_model(&state, &selected_model_id);
    let opencode_session_id = session_record.opencode_session_id.clone();
    let normalized_model = selected_model_id
        .split_once('/')
        .expect("configured model IDs were validated")
        .1
        .to_string();

    // A parent registry for `spawn_agent` / `subagent`: every base tool is
    // available to child agents (the tool builds filtered child registries
    // from it based on each profile's allowed tools). `spawn_agent`/`subagent`
    // are deliberately excluded so child agents cannot recursively spawn
    // subagents.
    let build_child_base_tools = || {
        let mut reg = ToolRegistry::new();
        reg.register(Arc::new(ReadTool));
        reg.register(Arc::new(WriteTool));
        reg.register(Arc::new(EditTool));
        reg.register(Arc::new(PatchTool));
        reg.register(Arc::new(ShellTool));
        reg.register(Arc::new(GlobTool));
        reg.register(Arc::new(GrepTool));
        reg.register(Arc::new(TodoTool::default()));
        reg.register(Arc::new(QuestionTool));
        reg.register(Arc::new(AgentTool::new(&workspace_root, None)));
        reg.register(Arc::new(SkillTool::for_workspace(&workspace_root)));
        for tool in &mcp_tools {
            reg.register(Arc::clone(tool));
        }
        reg.register(Arc::clone(&mcp_status_tool));
        register_web_tools(&mut reg, Arc::clone(&state.web_provider));
        reg
    };

    // Child profiles and tool calls may select any configured model. Resolve
    // each child's provider from the same explicit model catalog as the
    // foreground turn, rather than reusing the parent's provider protocol.
    let subagent_provider_state = state.clone();

    let spawn_agent_tool = SubagentTool::new(
        registry.clone(),
        Arc::clone(&provider),
        build_child_base_tools(),
        state.event_bus.clone(),
        workspace_root.clone(),
    )
    .with_tool_name("spawn_agent")
    .with_result_sink(state.db.clone())
    .with_child_control_registry(state.child_controls.clone())
    .with_permission_service(state.permission_service.clone())
    .with_max_provider_retries(state.max_provider_retries)
    .with_default_model(selected_model_id.clone())
    .with_available_models(state.available_model_ids())
    .with_provider_resolver({
        let state = subagent_provider_state.clone();
        move |model_id| {
            state
                .model_is_available(model_id)
                .then(|| resolve_provider_for_model(&state, model_id))
        }
    });
    tools.register(Arc::new(spawn_agent_tool));

    let subagent_tool = SubagentTool::new(
        registry,
        Arc::clone(&provider),
        build_child_base_tools(),
        state.event_bus.clone(),
        workspace_root.clone(),
    )
    .with_result_sink(state.db.clone())
    .with_child_control_registry(state.child_controls.clone())
    .with_permission_service(state.permission_service.clone())
    .with_max_provider_retries(state.max_provider_retries)
    .with_default_model(selected_model_id)
    .with_available_models(state.available_model_ids())
    .with_provider_resolver({
        let state = subagent_provider_state;
        move |model_id| {
            state
                .model_is_available(model_id)
                .then(|| resolve_provider_for_model(&state, model_id))
        }
    });
    tools.register(Arc::new(subagent_tool));

    let system_instructions = manager_system_prompt();
    let selected_skills = skills.selected_context(&skill_selection_input);
    let config = ContextConfig {
        system_prompt: Some(format!("{system_instructions}{selected_skills}")),
        instruction_files: instruction_files(&workspace_root, false),
        workspace_root,
        max_context_tokens: usize::MAX,
        model: Some(normalized_model.clone()),
        opencode_session_id,
    };
    let assembler = ContextAssembler::new(config).with_messages(history);

    let session = Session {
        id: session_record.id,
        project_id: session_record.project_id,
        parent_session_id: session_record.parent_session_id,
        agent: session_record.agent,
        title: session_record.title,
        status: session_record.status,
        messages: Vec::new(),
        created_at: session_record.created_at,
        updated_at: session_record.updated_at,
    };

    let title_provider = Arc::clone(&provider);
    let persistence = live_persistence::LivePersistence::new(state.db.clone(), session_id);
    let observer = persistence.observer();
    let mut runner = SessionRunner::new(
        session,
        provider,
        tools,
        state.event_bus.clone(),
        assembler,
        RunnerConfig {
            max_provider_retries: state.max_provider_retries,
            ..RunnerConfig::default()
        },
    )
    .with_permission_service(state.permission_service.clone())
    .with_message_observer(observer);

    // --- 9. Run the turn -----------------------------------------------------
    let turn_start = Instant::now();
    let (steer_tx, steer_rx) = tokio::sync::mpsc::unbounded_channel();
    state
        .active_steers
        .write()
        .expect("steer map lock poisoned")
        .insert(
            session_id,
            crate::routes::ActiveSteerSession {
                sender: steer_tx,
                skills: skills.clone(),
            },
        );
    let turn_result = runner
        .run_turn_with_inputs(accepted_inputs, cancel_token, steer_rx)
        .await;
    state
        .active_steers
        .write()
        .expect("steer map lock poisoned")
        .remove(&session_id);

    // --- 10. Persist generated assistant messages and tool calls -------------
    if matches!(turn_result, Err(AgentError::Cancelled)) {
        runner.close_interrupted_tool_calls("turn was cancelled");
    }
    let persist_result = persistence.finish(runner.messages());

    if turn_result.is_ok() && persist_result.is_ok() && !reaction_snapshot.is_empty() {
        if let Err(error) = state
            .db
            .acknowledge_reactions(&session_id, &reaction_snapshot)
        {
            publish_error(
                &state.event_bus,
                session_id,
                format!("failed to acknowledge subagent reports: {error}"),
            );
        }
    }

    // --- 11. Release active controls before publishing the terminal outcome --
    state
        .active_steers
        .write()
        .expect("steer map lock poisoned")
        .remove(&session_id);
    state
        .active_cancellations
        .write()
        .expect("cancellation map lock poisoned")
        .remove(&session_id);

    // --- 12. Background LLM titling for untitled / initial sessions ---------
    //
    // Detached so it never blocks the turn response. The resolved provider is
    // asked to distill the user prompt into a concise title; once the stream
    // finishes the title is persisted and a `SessionRenamed` event is emitted
    // so clients (including the TUI) can refresh the session title.
    if needs_auto_title {
        let state = state.clone();
        let user_prompt = user_content.clone();
        let title_model = normalized_model;
        tokio::spawn(async move {
            let provider = title_provider;
            let prompt = format!(
                "Generate a concise 3 to 5 word title for a conversation starting with: {user_prompt}. Output ONLY the title."
            );
            let request =
                CompletionRequest::new(title_model, vec![Message::user(session_id, prompt)]);
            let fallback = provisional_title(&user_prompt);
            let mut title = String::new();
            if let Ok(mut stream) = provider.stream(&request).await {
                while let Some(chunk) = stream.next().await {
                    match chunk {
                        Ok(StreamChunk::Content(delta)) => title.push_str(&delta),
                        Ok(StreamChunk::Done(_)) => break,
                        Ok(_) => {}
                        Err(_) => break,
                    }
                }
            }
            let mut clean_title = title
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .trim_matches('"')
                .trim_matches('\'')
                .trim()
                .to_string();
            if clean_title.is_empty() {
                clean_title = fallback;
            }
            if clean_title.is_empty() {
                return;
            }
            let _ = state
                .db
                .update_session_title(&session_id, Some(clean_title.clone()));
            let _ = state.event_bus.publish(SystemEvent::SessionRenamed {
                session_id,
                title: clean_title,
            });
        });
    }

    // Terminal events are published once, after persistence and active-token
    // cleanup, so clients cannot drain the queue twice or race a stale steer.
    match (turn_result, persist_result) {
        (Err(AgentError::Cancelled), persist_res) => {
            let _ = state.event_bus.publish(SystemEvent::TurnCompleted {
                session_id,
                duration_ms: turn_start.elapsed().as_millis() as u64,
            });
            let _ = state
                .db
                .update_session_status(&session_id, SessionStatus::Idle);
            let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
                session_id,
                status: SessionStatus::Idle,
            });
            if let Err(error) = persist_res {
                tracing::warn!(session_id = %session_id, error = %error, "failed to persist cancelled turn");
            }
        }
        (
            Ok(mahcode_agent::runner::TurnResult::QuestionAsked {
                question_tool_call,
                message_id,
                ..
            }),
            Ok(()),
        ) => match question_requested_event(session_id, message_id, question_tool_call) {
            Ok(event) => {
                let _ = state.event_bus.publish(event);
                let _ = state
                    .db
                    .update_session_status(&session_id, SessionStatus::Idle);
                let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
                    session_id,
                    status: SessionStatus::Idle,
                });
            }
            Err(error) => {
                let _ = state
                    .db
                    .update_session_status(&session_id, SessionStatus::Faulted);
                let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
                    session_id,
                    status: SessionStatus::Faulted,
                });
                publish_error(&state.event_bus, session_id, error);
            }
        },
        (Ok(_), Ok(())) => {
            let _ = state.event_bus.publish(SystemEvent::TurnCompleted {
                session_id,
                duration_ms: turn_start.elapsed().as_millis() as u64,
            });
            let _ = state
                .db
                .update_session_status(&session_id, SessionStatus::Idle);
            let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
                session_id,
                status: SessionStatus::Idle,
            });
        }
        (turn_result, persist_result) => {
            let _ = state
                .db
                .update_session_status(&session_id, SessionStatus::Faulted);
            let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
                session_id,
                status: SessionStatus::Faulted,
            });
            let mut errors = Vec::new();
            if let Err(error) = turn_result {
                errors.push(error.to_string());
            }
            if let Err(error) = persist_result {
                errors.push(format!("failed to persist turn results: {error}"));
            }
            publish_error(&state.event_bus, session_id, errors.join("; "));
        }
    }
}

fn register_web_tools(
    registry: &mut ToolRegistry,
    provider: Arc<crate::web_provider::WebProvider>,
) {
    registry.register(Arc::new(WebSearchTool::new(Arc::clone(&provider))));
    registry.register(Arc::new(WebFetchTool::new(Arc::clone(&provider))));
    registry.register(Arc::new(WebCrawlTool::new(Arc::clone(&provider))));
    registry.register(Arc::new(WebScreenshotTool::new(provider)));
}

/// Completes a persisted interactive question call and resumes the original
/// assistant turn using its stored tool result.
pub async fn dispatch_answer_question(
    state: AppState,
    session_id: SessionId,
    message_id: MessageId,
    call_id: String,
    answer: String,
) {
    let lock = state.db.turn_lock(session_id);
    let _guard = lock.lock().await;
    match state
        .db
        .answer_question_call(&session_id, message_id, &call_id, &answer)
    {
        Ok(true) => {
            let selected_model = match state.db.get_session(&session_id) {
                Ok(session) => session.and_then(|session| session.selected_model),
                Err(error) => {
                    publish_error(
                        &state.event_bus,
                        session_id,
                        format!("failed to load session model for question continuation: {error}"),
                    );
                    return;
                }
            };
            dispatch_turn_locked(state, session_id, Vec::new(), selected_model, None, None).await;
        }
        Ok(false) => publish_error(
            &state.event_bus,
            session_id,
            "the question is no longer pending or the answer was already submitted".to_string(),
        ),
        Err(error) => publish_error(
            &state.event_bus,
            session_id,
            format!("failed to save question answer: {error}"),
        ),
    }
}

pub(crate) fn question_requested_event(
    session_id: SessionId,
    message_id: MessageId,
    call: ToolCall,
) -> Result<SystemEvent, String> {
    let args: QuestionArgs = serde_json::from_value(call.arguments)
        .map_err(|error| format!("invalid question tool arguments: {error}"))?;
    if args.options.len() < 2 {
        return Err("question tool must provide at least two options".to_string());
    }
    let options = args
        .options
        .into_iter()
        .map(|option| match option {
            QuestionOption::Label(label) => EventQuestionOption {
                label,
                description: String::new(),
                recommended: false,
            },
            QuestionOption::Detailed {
                label,
                description,
                recommended,
            } => EventQuestionOption {
                label,
                description,
                recommended,
            },
        })
        .collect();
    Ok(SystemEvent::QuestionRequested {
        session_id,
        message_id,
        call_id: call.id,
        question: args.question,
        options,
        multi: args.is_multi_select.unwrap_or(false),
    })
}

pub(crate) fn event_from_pending_question(
    session_id: SessionId,
    record: ToolCallRecord,
) -> Result<SystemEvent, String> {
    let message_id = record
        .message_id
        .ok_or_else(|| "pending question has no assistant message id".to_string())?;
    let prefix = format!("{message_id}:");
    let call_id = record
        .id
        .strip_prefix(&prefix)
        .ok_or_else(|| "pending question has an invalid tool call id".to_string())?;
    question_requested_event(
        session_id,
        message_id,
        ToolCall {
            id: call_id.to_string(),
            name: record.tool_name,
            arguments: record.arguments,
        },
    )
}

/// Reconstructs the full domain [`Message`] history for `session_id`,
/// pairing persisted [`Role::Assistant`] messages with their [`ToolCall`]s
/// and emitting matching [`Role::Tool`] result messages with valid `call_id`s
/// so multi-turn provider requests retain complete tool context.
///
/// When the session has been compacted via `/compact`, only messages starting
/// from the most recent `<conversation-checkpoint>` system message are included
/// in the returned LLM context, while earlier rows remain in SQLite so the
/// user's visual transcript stays intact.
pub(crate) fn load_session_history(
    db: &Database,
    session_id: &SessionId,
) -> Result<Vec<Message>, ServerError> {
    let all_records = db.list_messages(session_id)?;
    let tool_records = db.list_tool_calls(session_id)?;

    let start_idx = all_records
        .iter()
        .rposition(|r| r.role == Role::System && r.content.starts_with("<conversation-checkpoint>"))
        .unwrap_or(0);
    let records = &all_records[start_idx..];

    let mut calls_by_message: std::collections::HashMap<MessageId, Vec<ToolCallRecord>> =
        std::collections::HashMap::new();
    for tc in tool_records {
        if let Some(msg_id) = tc.message_id {
            calls_by_message.entry(msg_id).or_default().push(tc);
        }
    }

    let mut history = Vec::with_capacity(records.len());
    for record in records {
        if record.role == Role::Tool {
            // Reconstructed directly from `calls_by_message` below so every
            // tool result carries its exact `call_id`.
            continue;
        }
        let msg_tool_records = calls_by_message.remove(&record.id).unwrap_or_default();
        let mut tool_calls = Vec::with_capacity(msg_tool_records.len());
        let mut tool_messages = Vec::with_capacity(msg_tool_records.len());

        let prefix = format!("{}:", record.id);
        for tc in msg_tool_records {
            let raw_call_id = tc.id.strip_prefix(&prefix).unwrap_or(&tc.id).to_string();
            tool_calls.push(ToolCall {
                id: raw_call_id.clone(),
                name: tc.tool_name,
                arguments: tc.arguments,
            });
            let output = tc
                .result
                .unwrap_or_else(|| "Interactive prompt presented to user.".to_string());
            tool_messages.push(Message::tool(
                record.session_id,
                &raw_call_id,
                &output,
                tc.is_error,
            ));
        }

        history.push(Message {
            id: record.id,
            session_id: record.session_id,
            role: record.role,
            content: record.content.clone(),
            tool_calls,
            tool_results: Vec::new(),
            thinking: record.thinking.clone(),
            token_usage: record.token_usage,
            created_at: record.created_at,
        });
        history.extend(tool_messages);
    }
    Ok(history)
}

/// Best-effort publication of an error event for `session_id`.
pub(crate) fn publish_error(bus: &EventBus, session_id: SessionId, message: String) {
    let _ = bus.publish(SystemEvent::ErrorOccurred {
        session_id: Some(session_id),
        message,
    });
}

#[cfg(test)]
#[path = "dispatch_tests.rs"]
mod dispatch_tests;

#[cfg(test)]
#[path = "dispatch_retry_tests.rs"]
mod dispatch_retry_tests;
