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

use async_trait::async_trait;
use chrono::Utc;
use futures_util::StreamExt;
use futures_util::stream::iter;
use mahcode_agent::{
    AgentRegistry, SkillRegistry, SubagentTool,
    context::{ContextAssembler, ContextConfig},
    instruction_files,
    runner::{CancellationToken, RunnerConfig, SessionRunner},
};
use mahcode_core::{
    EventBus, Message, MessageId, Role, Session, SessionId, SessionStatus, SystemEvent, ToolCall,
    tool::ToolRegistry,
};
use mahcode_provider::{
    BoxStreamChunk, ChatGptProvider, CompletionRequest, LlmProvider, ProviderError, StreamChunk,
    openai::{OpenAiConfig, OpenAiProvider},
};
use mahcode_tools::{
    edit::EditTool, glob::GlobTool, grep::GrepTool, patch::PatchTool, question::QuestionTool,
    read::ReadTool, shell::ShellTool, todo::TodoTool, write::WriteTool,
};
use tracing::debug;
use uuid::Uuid;

use crate::AppState;
use crate::db::{Database, ProjectRecord, SessionRecord, ToolCallRecord};
use crate::error::ServerError;

// ---------------------------------------------------------------------------
// EchoProvider — built-in fallback when no external credentials exist
// ---------------------------------------------------------------------------

/// Built-in LLM provider used when no external credentials are configured.
///
/// Streams a helpful explanation of how to configure API keys or a WireLLM
/// gateway, and answers a few basic commands so a turn is never a dead end.
#[derive(Clone, Debug, Default)]
struct EchoProvider;

impl EchoProvider {
    /// Helpful onboarding text shown when no provider is configured.
    fn help_text() -> String {
        concat!(
            "No LLM provider is configured for this session.\n\n",
            "Responses are handled by a built-in fallback that can only explain or echo.\n",
            "To get real model replies, configure one of these environment variables\n",
            "and restart the daemon:\n",
            "  - ANTHROPIC_API_KEY   (Anthropic Claude)\n",
            "  - OPENAI_API_KEY      (OpenAI and OpenAI-compatible endpoints)\n",
            "  - GEMINI_API_KEY      (Google Gemini)\n\n",
            "Or point at a WireLLM-compatible gateway:\n",
            "  - WIRELLM_BASE_URL=https://gateway.example.com/v1\n\n",
            "Basic commands: `help`, `echo <text>`, `status`.",
        )
        .to_string()
    }

    /// Turn the user's input into a response. Recognizes `help`, `echo ...`,
    /// and `status`; anything else gets the configuration explanation.
    fn response(user_text: &str) -> String {
        let trimmed = user_text.trim();
        if trimmed.is_empty() {
            return Self::help_text();
        }
        match trimmed.to_lowercase().as_str() {
            "help" => Self::help_text(),
            s if s.starts_with("echo ") => trimmed["echo ".len()..].trim().to_string(),
            "status" => [
                "Provider: echo (built-in fallback)",
                "External LLM provider: not configured",
                "Set ANTHROPIC_API_KEY, OPENAI_API_KEY, GEMINI_API_KEY, or WIRELLM_BASE_URL and restart the daemon.",
            ]
            .join("\n"),
            s if s.starts_with("summarize our conversation") => [
                "### Objective & Current Goal",
                "Interactive coding session compacted.",
                "### Constraints & Technical Decisions",
                "Retained active session context and decisions.",
                "### Completed Work & Key Files",
                "Previous turns summarized into this checkpoint.",
                "### Active State & Next Steps",
                "Ready to continue from the compacted checkpoint.",
            ]
            .join("\n"),
            _ => {
                let mut message = Self::help_text();
                message.push_str(
                    "\n\nYour message was delivered, but no model is connected to answer it.\n",
                );
                message.push_str("Try `help`, `echo <text>`, or `status`.");
                message
            }
        }
    }
}

#[async_trait]
impl LlmProvider for EchoProvider {
    fn provider_name(&self) -> &'static str {
        "echo"
    }

    async fn stream(&self, req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        let user_text = req
            .messages
            .iter()
            .rev()
            .find(|message| message.role == Role::User)
            .map(|message| message.content.as_str())
            .unwrap_or("");
        let response = Self::response(user_text);
        let mut chunks: Vec<StreamChunk> = response
            .split_whitespace()
            .map(|word| StreamChunk::Content(format!("{word} ")))
            .collect();
        chunks.push(StreamChunk::Done(None));
        Ok(Box::pin(iter(chunks.into_iter().map(Ok))) as BoxStreamChunk)
    }
}

// ---------------------------------------------------------------------------
// Provider resolution
// ---------------------------------------------------------------------------

/// Resolve the LLM provider for a turn.
///
/// Resolution is strictly config-driven — no ambient scanning of vendor API
/// keys. Precedence:
/// 1. An explicitly configured provider instance on [`AppState`]
///    (`state.provider`); this covers explicitly configured vendor providers
///    such as Anthropic/Gemini injected as instances.
/// 2. A WireLLM-compatible gateway: `state.wirellm_url` else the
///    `WIRELLM_BASE_URL` env var, when non-empty, yields an OpenAI-shaped
///    provider keyed by `state.wirellm_key` else `WIRELLM_API_KEY` else `""`.
/// 3. Explicit OpenAI-compatible config: `OPENAI_API_BASE` or
///    `OPENAI_API_KEY` set in the environment → `OpenAiProvider` (key from
///    `OPENAI_API_KEY`, base from `OPENAI_API_BASE` when set).
/// 4. Else → the built-in [`EchoProvider`].
pub(crate) fn resolve_provider(state: &AppState) -> Arc<dyn LlmProvider> {
    if let Some(provider) = state.provider.as_ref() {
        return Arc::clone(provider);
    }

    // WireLLM-compatible gateway (OpenAI-shaped chat completions).
    let env_url = std::env::var("WIRELLM_BASE_URL").ok();
    let url = state
        .wirellm_url
        .as_deref()
        .or(env_url.as_deref())
        .filter(|url| !url.trim().is_empty());
    if let Some(url) = url {
        let env_key = std::env::var("WIRELLM_API_KEY").ok();
        let key = state
            .wirellm_key
            .as_deref()
            .or(env_key.as_deref())
            .unwrap_or("");
        debug!(%url, "resolved WireLLM-compatible OpenAI provider");
        return Arc::new(OpenAiProvider::new(
            OpenAiConfig::new(key).with_base_url(url.to_string()),
        ));
    }

    // Explicit OpenAI-compatible configuration from the environment.
    if std::env::var("OPENAI_API_BASE").is_ok() || std::env::var("OPENAI_API_KEY").is_ok() {
        let key = std::env::var("OPENAI_API_KEY").unwrap_or_default();
        let config = OpenAiConfig::new(&key);
        let config = match std::env::var("OPENAI_API_BASE").ok() {
            Some(base) => config.with_base_url(base),
            None => config,
        };
        debug!("resolved OpenAI-compatible provider from environment");
        return Arc::new(OpenAiProvider::new(config));
    }

    debug!("no external LLM credentials configured; using built-in echo provider");
    Arc::new(EchoProvider)
}

/// Resolve the provider selected by an explicitly configured `provider/model`
/// identifier. ChatGPT subscription inference is opt-in through the
/// `chatgpt/` provider prefix and never changes the configured model list.
pub(crate) fn resolve_provider_for_model(state: &AppState, model_id: &str) -> Arc<dyn LlmProvider> {
    if model_id
        .split_once('/')
        .is_some_and(|(provider, slug)| provider == "chatgpt" && !slug.is_empty())
    {
        let config_dir = mahcode_provider::chatgpt_auth::default_config_dir();
        return Arc::new(ChatGptProvider::new(config_dir));
    }
    if let Some(provider) = state.provider.as_ref() {
        return Arc::clone(provider);
    }
    resolve_provider(state)
}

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
    if !state.models.contains_key(id) {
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
            Ok((
                SessionRecord {
                    id: session.id,
                    project_id: session.project_id,
                    parent_session_id: None,
                    selected_model: None,
                    agent: session.agent,
                    title: session.title,
                    status: session.status,
                    created_at: session.created_at,
                    updated_at: session.updated_at,
                },
                true,
            ))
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
    if accepted_inputs.is_empty() {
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
    tools.register(Arc::new(TodoTool::default()));
    tools.register(Arc::new(QuestionTool));

    // Discover agent profiles through the shared priority registry. When no
    // matching profile file exists, the tool synthesizes the agent on the fly.
    let registry = AgentRegistry::discover(&workspace_root, None);
    let skills = SkillRegistry::discover(&workspace_root);

    // --- 8. Provider + context assembler ------------------------------------
    let provider = resolve_provider_for_model(&state, &selected_model_id);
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
    .with_default_model(selected_model_id.clone())
    .with_available_models(state.models.keys().cloned())
    .with_provider_resolver({
        let state = subagent_provider_state.clone();
        move |model_id| {
            state
                .models
                .contains_key(model_id)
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
    .with_default_model(selected_model_id)
    .with_available_models(state.models.keys().cloned())
    .with_provider_resolver({
        let state = subagent_provider_state;
        move |model_id| {
            state
                .models
                .contains_key(model_id)
                .then(|| resolve_provider_for_model(&state, model_id))
        }
    });
    tools.register(Arc::new(subagent_tool));

    let system_instructions = format!(
        concat!(
            "You are mahcode, an interactive pure-Rust coding assistant.\n",
            "Conversation & Tool Discipline:\n",
            "- Treat every session as a fresh, isolated conversation. Do NOT assume leftover files or agent profiles on disk belong to the current conversation unless the user mentions them.\n",
            "- When the user sends a greeting, asks a general question (e.g. \"can you help me?\"), or sends a brief/ambiguous follow-up (e.g. \"and\"), reply conversationally and ask what they would like to do. Do NOT autonomously scan the workspace, read files, or spawn agents unless the user asks you to inspect files or perform a task.\n",
            "- Never call `spawn_agent` / `subagent` or modify files unless the user explicitly asks you to run an agent or make changes.\n",
            "Spawning Agents (`spawn_agent` / `subagent`) when requested:\n",
            "- An agent is an isolated child/background process with its own context and tool loop.\n",
            "- If a specific agent file exists (e.g. in `.mc/agents/<name>.md`, `.mahcode/agents/<name>.md`, or `.opencode/agents/<name>.md`, or specified via `path`), ",
            "`spawn_agent` loads its initial settings (`system_prompt`, `model`, `tools`) automatically.\n",
            "- If no predefined agent profile is found, invent the agent on the fly by calling ",
            "`spawn_agent({{ \"name\": \"<role-name>\", \"model\": \"{model}\", \"prompt\": \"<task instructions>\", \"system_prompt\": \"<agent persona/instructions>\" }})` ",
            "or `spawn_agent({{ \"path\": \"<path-to-agent.md>\", \"prompt\": \"<task instructions>\" }})`.\n",
            "- Always pass your current model (`\"{model}\"`) unless the user explicitly instructed you to use a specific model."
        ),
        model = normalized_model,
    );
    let selected_skills = skills.selected_context(&skill_selection_input);
    let config = ContextConfig {
        system_prompt: Some(format!("{system_instructions}{selected_skills}")),
        instruction_files: instruction_files(&workspace_root, false),
        workspace_root,
        max_context_tokens: 1_000_000,
        model: Some(normalized_model.clone()),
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
    let mut runner = SessionRunner::new(
        session,
        provider,
        tools,
        state.event_bus.clone(),
        assembler,
        RunnerConfig::default(),
    );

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
    let persist_result = persist_turn_messages(&state.db, session_id, &runner);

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

/// Persist every message a turn generated, skipping the user message (it was
/// already written before the turn started), plus each assistant tool
/// invocation and its captured output.
fn persist_turn_messages(
    db: &Database,
    session_id: SessionId,
    runner: &SessionRunner,
) -> Result<(), ServerError> {
    let mut tool_outputs: std::collections::HashMap<String, (String, bool)> =
        std::collections::HashMap::new();
    for message in runner.messages().iter().skip(1) {
        if message.role == Role::Tool {
            for res in &message.tool_results {
                tool_outputs.insert(res.call_id.clone(), (res.output.clone(), res.is_error));
            }
        }
    }

    for message in runner.messages().iter().skip(1) {
        match message.role {
            Role::Assistant => {
                db.insert_message(message)?;
                for call in &message.tool_calls {
                    let (result, is_error) = tool_outputs
                        .get(&call.id)
                        .map(|(out, err)| (Some(out.clone()), *err))
                        .unwrap_or((None, false));
                    db.insert_tool_call(&ToolCallRecord {
                        id: format!("{}:{}", message.id, call.id),
                        session_id,
                        message_id: Some(message.id),
                        tool_name: call.name.clone(),
                        arguments: call.arguments.clone(),
                        result,
                        is_error,
                        duration_ms: None,
                        created_at: message.created_at,
                    })?;
                }
            }
            Role::Tool => {
                db.insert_message(message)?;
            }
            Role::User | Role::System => {}
        }
    }
    Ok(())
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
