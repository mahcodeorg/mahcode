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

use std::sync::Arc;
use std::time::Instant;

use mahcode_agent::{
    AgentRegistry, AgentTool, SkillRegistry, SkillTool, SubagentTool,
    context::{ContextAssembler, ContextConfig},
    error::AgentError,
    instruction_files,
    runner::{CancellationToken, RunnerConfig, SessionRunner},
    subagent_tool_policy::filter_registry,
    system_prompts::manager_system_prompt,
};
use mahcode_core::{Message, MessageId, Session, SessionId, SessionStatus, SystemEvent, tool::ToolRegistry};
use mahcode_core::tool_deferral::{OnDemandSettings, ToolSource};
use mahcode_tools::{
    edit::EditTool, glob::GlobTool, grep::GrepTool, patch::PatchTool, question::QuestionTool,
    read::ReadTool, shell::ShellTool, todo::TodoTool, write::WriteTool,
};

use crate::AppState;
use crate::ws_outbox::WsOutbox;
use crate::web_tools::register_web_tools;

#[cfg(test)]
use crate::dispatch_provider::resolve_provider;
use crate::personal::lock::attach::provider_for;
pub(crate) use crate::dispatch_provider::resolve_provider_for_model;

#[path = "dispatch_history.rs"]
mod history;
#[path = "dispatch_outcome.rs"]
mod outcome;
#[path = "dispatch_live_persistence.rs"]
mod live_persistence;
#[path = "dispatch_question.rs"]
mod question;
#[path = "dispatch_session.rs"]
mod session_bootstrap;
pub(crate) use session_bootstrap::load_or_create_session;
use outcome::{child_status_tool, fault_turn};
pub(crate) use outcome::publish_error;
pub(crate) use question::{event_from_pending_question, question_requested_event};
pub(crate) use question::dispatch_answer_question_locked;
pub use question::dispatch_answer_question;
pub(crate) use history::{is_compaction_continuation, load_full_history, load_session_history};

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
/// 5. Set up the standard tool registry and resolve the provider.
/// 6. Assemble context from the message history and run
///    [`SessionRunner::run_turn`]. The runner streams `ThinkingDelta`,
///    `TokenDelta`, `ToolStarted`, and `ToolCompleted` events to the event bus,
///    which the WebSocket multiplexer forwards to subscribed clients.
/// 7. Persist every generated assistant message and tool call, mark the session
///    `Idle` (or `Faulted` on failure), emit the status change, and release the
///    cancellation token.
///
pub(crate) use crate::dispatch_provider::resolve_configured_model;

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
    ack_tx: Option<WsOutbox>,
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
    ack_tx: Option<WsOutbox>,
    batch_id: Option<MessageId>,
) {
    let ticket = crate::turn_queue::QueuedTurn::enter(&state.db, session_id);
    crate::turn_queue::dispatch_turn_queued(
        state, session_id, messages, model, ack_tx, batch_id, ticket,
    )
    .await;
}

pub(crate) fn join_external_batch_prompt(accepted_inputs: &[String], fallback: &str) -> String {
    if accepted_inputs.is_empty() { fallback.to_string() } else { accepted_inputs.join("\n\n") }
}
pub(crate) async fn dispatch_turn_locked(
    state: AppState,
    session_id: SessionId,
    mut messages: Vec<(String, Option<MessageId>)>,
    model: Option<String>,
    mut ack_tx: Option<WsOutbox>,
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
    let mut workspace_root = crate::routes_git::resolve_session_workspace(&project, &session_record);
    // Before anything asks what this turn may do.
    if !is_question_resume && let Err(error) = state.db.begin_turn(&session_id, &messages) {
        publish_error(&state.event_bus, session_id, format!("failed to set the turn's limits: {error}"));
        return;
    }
    // A locked bot's sessions work in its folder, wherever they were made.
    let locked = crate::personal::policy_for(&state.db, session_id).filter(|p| p.locked());
    if let Some(policy) = &locked {
        if let Some(reason) = crate::personal::lock::sandbox::turn_refusal_for(std::env::consts::OS) {
            publish_error(&state.event_bus, session_id, reason.to_string());
            return;
        }
        workspace_root = policy.folder.clone();
    }
    // What a path written in a message may send to the model.
    let file_roots: Option<Arc<[std::path::PathBuf]>> = locked.as_ref().map(|policy| {
        let mut roots =
            vec![policy.folder.clone(), state.transcript_mgr.attachments_dir(&session_id)];
        if policy.bot_turn.is_none() {
            let shared = crate::personal::access::folders::usable(&state, &policy.bot_id);
            roots.extend(shared.into_iter().map(|folder| folder.path));
        }
        Arc::from(roots)
    });
    let locked = locked.is_some();

    // A model switch may summarize first; history is read after that.
    let incoming = crate::engine_switch::Incoming { messages: &mut messages, model: model.as_deref(), ack_tx: &mut ack_tx, batch_id };
    let Some(switch) = crate::engine_switch::prepare(&state, &session_record, incoming).await else {
        return;
    };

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
        Ok(messages) => crate::bot_compactor::apply_bot_checkpoint_to_native_history(&state, session_id, messages),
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
    let is_placeholder_title = crate::session_titler::apply_provisional_title_if_placeholder(
        &state,
        session_id,
        session_record.title.as_deref(),
        &user_content,
    );
    let needs_auto_title = is_lazy_created || is_placeholder_title;

    // --- 4. Persist the user message ----------------------------------------
    let mut accepted_inputs = Vec::new();
    let mut accepted_ids = Vec::new();
    let mut note_anchor = None;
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
            let _ = state.db.bump_message_after_latest(&session_id, &user_message.id);
            crate::message_origin::publish_user_message_added(&state, &user_message);
            note_anchor.get_or_insert(user_message.id);
            accepted_inputs.push(content);
        }
        if let Some(message_id) = message_id {
            accepted_ids.push(message_id);
        }
    }
    crate::held_messages::delivered(&state, session_id, &accepted_ids);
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
    if !is_question_resume
        && let Err(error) = state.db.clear_stop_latch(&session_id)
    {
        publish_error(
            &state.event_bus,
            session_id,
            format!("failed to clear stopped-session latch: {error}"),
        );
        return;
    }

    let requested_model = model
        .clone()
        .or_else(|| session_record.selected_model.clone());

    let external_engine = crate::dispatch_external::detect_external_engine(
        model.as_deref(),
        &session_record.agent,
        session_record.selected_model.as_deref(),
    );

    let registry = AgentRegistry::discover(&workspace_root, None);
    let profile_tools = registry
        .get(&session_record.agent)
        .and_then(|profile| profile.tools.clone());

    if let Some(engine) = external_engine {
        if let Err(error) =
            crate::dispatch_external::validate_external_dispatch(engine, profile_tools.is_some())
        {
            fault_turn(&state, session_id, error);
            return;
        }
        let selected_model = requested_model;
        if let Some(ref m) = selected_model {
            let _ = state.db.update_session_selected_model(&session_id, Some(m));
            if session_record.selected_model.as_deref() != Some(m.as_str()) {
                let _ = state.event_bus.publish(SystemEvent::SessionModelChanged {
                    session_id,
                    selected_model: Some(m.clone()),
                });
            }
        }
        if needs_auto_title {
            crate::session_titler::spawn_auto_title_task(
                state.clone(),
                session_id,
                user_content.clone(),
                selected_model.clone(),
            );
        }
        let external_user_content = join_external_batch_prompt(&accepted_inputs, &user_content);
        crate::dispatch_external::dispatch_external_turn(
            state,
            session_id,
            &session_record,
            &workspace_root,
            &external_user_content,
            selected_model.as_deref(),
            engine,
            switch,
        )
        .await;
        return;
    }

    // Keep the user's input in the transcript even when model configuration
    // is invalid. A later send then sees this unanswered message as part of
    // the conversation history.
    // The session's selected model applies when the message carries no
    // override; only a session without one falls back to `default_model`.
    // (Using only the per-message model silently routed MCP/API-started turns
    // to the default model and overwrote the session's choice.)
    let selected_model_id = match resolve_configured_model(&state, requested_model.as_deref()) {
        Ok(id) => {
            let _ = state.db.update_session_selected_model(&session_id, Some(&id));
            if session_record.selected_model.as_deref() != Some(id.as_str()) {
                let _ = state.event_bus.publish(SystemEvent::SessionModelChanged {
                    session_id,
                    selected_model: Some(id.clone()),
                });
            }
            id
        }
        Err(error) => {
            fault_turn(&state, session_id, error.to_string());
            return;
        }
    };
    let (base_model_id, effort) =
        crate::dispatch_provider::parse_model_and_effort(&selected_model_id);
    let history = crate::engine_switch::without_left_out(&state, session_id, &selected_model_id, history);

    let _ = state.event_bus.publish(
        crate::watchdog_runtime::compaction_settings_event_for_model(
            &state,
            session_id,
            Some(&base_model_id),
        ),
    );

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
    crate::bot_quota_resume::spawn_check_for_session(&state, session_id);

    // --- 6. Register cancellation & note a model switch ---------------------
    let cancel_token = crate::engine_migration::start_native_turn(
        &state,
        &session_record,
        history.len(),
        &selected_model_id,
        switch,
    );

    // --- 7. Tool registry ---------------------------------------------------
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(ReadTool));
    tools.register(Arc::new(WriteTool));
    tools.register(Arc::new(EditTool));
    tools.register(Arc::new(PatchTool));
    tools.register(Arc::new(ShellTool));
    for tool in mahcode_tools::process_tools() {
        tools.register(tool);
    }
    tools.register(Arc::new(GlobTool));
    tools.register(Arc::new(GrepTool));
    tools.register(Arc::new(state.todo_tool_for_session(&session_id)));
    tools.register(Arc::new(QuestionTool));

    // External MCP servers stay live for the turn: tools added, changed or
    // removed while it runs are picked up by `tool_search` / `tool_call`.
    let policy = crate::personal::policy_for(&state.db, session_id);
    // MCP servers are programs: a locked bot, which can write its folder's
    // settings, gets none started.
    let mcp = match locked {
        true => None,
        false => Some(crate::mcp_client::LiveMcpSource::connect(&workspace_root).await),
    };
    let (mcp_tools, mcp_statuses) =
        mcp.as_ref().map(|mcp| (mcp.snapshot(), mcp.statuses())).unwrap_or_default();
    if mcp.is_some() {
        crate::mcp_client::McpStatusCache::global().record(&workspace_root, &mcp_statuses);
    }
    let mut on_demand = OnDemandSettings { source: mcp.map(|mcp| mcp as _), ..Default::default() };
    for tool in &mcp_tools {
        tools.register(Arc::clone(tool));
    }
    // mahcode's own tools are built in. Subagents (dispatched here or spawned
    // below) get them only when the user's configuration granted them.
    let self_granted = !locked && crate::mcp_client::self_granted(&workspace_root);
    let builtin =
        session_record.parent_session_id.is_none() || self_granted || policy.is_some();
    let child_mcp_status_tool = child_status_tool(&state, &mcp_statuses, self_granted);
    let mut mcp_statuses = mcp_statuses;
    if builtin {
        crate::native_mcp::register(&mut tools, &state, Some(session_id));
        mcp_statuses.insert(0, crate::native_mcp::status(&state));
    }
    crate::telegram::tool::load_directly(&state, session_id, &mut tools, &mut on_demand);
    crate::personal::messages::tool::load_directly(&state, session_id, &mut tools, &mut on_demand);
    crate::bot_context_search::load_directly(&state, session_id, &mut tools, &mut on_demand);
    tools.register(crate::mcp_client::status_tool(mcp_statuses));
    register_web_tools(&mut tools, Arc::clone(&state.web_provider));
    #[cfg(all(unix, feature = "browser"))]
    mahcode_browser::tools::register_with_bridge(&mut tools, crate::browser_pin::current_bridge());
    if crate::memory_settings::ReflectionSettings::load(&state.db).expose_to_agents {
        // `memory_search` / `memory_remember` cover the rest when built in.
        let memory = if builtin {
            crate::memory_tool::MemoryTool::manage_only(state.clone())
        } else {
            crate::memory_tool::MemoryTool::new(state.clone())
        };
        tools.register(Arc::new(memory));
    }

    // Skill files may be, or link to, anything on this computer.
    let skills = if locked { SkillRegistry::default() } else { SkillRegistry::discover(&workspace_root) };
    tools.register(Arc::new(AgentTool::new(&workspace_root, None)));
    tools.register(Arc::new(SkillTool::for_workspace(&workspace_root)));
    for tool in crate::child_control_tools::child_control_tools(
        state.child_controls.clone(),
        Arc::clone(&state.db),
    ) {
        tools.register(tool);
    }

    // --- 8. Provider + context assembler ------------------------------------
    let provider = provider_for(&state, &base_model_id, file_roots.as_ref());
    tracing::info!(
        %session_id,
        model = %base_model_id,
        endpoint = %state.discovered_model(&base_model_id).map(|m| m.base_url).unwrap_or_else(|| "default provider".to_string()),
        "native turn model resolved"
    );
    let inference_session_id = session_record.inference_session_id.clone();
    let normalized_model = base_model_id
        .split_once('/')
        .expect("configured model IDs were validated")
        .1
        .to_string();

    if needs_auto_title {
        crate::session_titler::spawn_auto_title_task(
            state.clone(),
            session_id,
            user_content.clone(),
            Some(base_model_id.clone()),
        );
    }

    // A parent registry for `spawn_agent` / `subagent`: every base tool is
    // available to child agents (the tool builds filtered child registries
    // from it based on each profile's allowed tools). `spawn_agent`/`subagent`
    // are deliberately excluded so child agents cannot recursively spawn
    // subagents.
    let build_child_base_tools = || {
        let mut reg = ToolRegistry::new();
        reg.set_on_demand(on_demand.clone());
        reg.register(Arc::new(ReadTool));
        reg.register(Arc::new(WriteTool));
        reg.register(Arc::new(EditTool));
        reg.register(Arc::new(PatchTool));
        reg.register(Arc::new(ShellTool));
        for tool in mahcode_tools::process_tools() {
            reg.register(tool);
        }
        reg.register(Arc::new(GlobTool));
        reg.register(Arc::new(GrepTool));
        reg.register(Arc::new(TodoTool::default()));
        reg.register(Arc::new(QuestionTool));
        reg.register(Arc::new(AgentTool::new(&workspace_root, None)));
        reg.register(Arc::new(SkillTool::for_workspace(&workspace_root)));
        for tool in &mcp_tools {
            reg.register(Arc::clone(tool));
        }
        if self_granted {
            crate::native_mcp::register(&mut reg, &state, None);
            // Only a bot itself sends Telegram messages.
            reg.remove(&crate::telegram::tool::native_name());
        }
        reg.register(Arc::clone(&child_mcp_status_tool));
        register_web_tools(&mut reg, Arc::clone(&state.web_provider));
        #[cfg(all(unix, feature = "browser"))]
        mahcode_browser::tools::register_with_bridge(&mut reg, crate::browser_pin::current_bridge());
        reg
    };

    // Child profiles and tool calls may select any configured model. Resolve
    // each child's provider from the same explicit model catalog as the
    // foreground turn, rather than reusing the parent's provider protocol.
    let subagent_provider_state = state.clone();

    let permission_mode =
        crate::routes_permissions::effective_permission_mode_for_session(&state, &session_record);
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
    .with_permission_mode(permission_mode)
    .with_workspace_provisioner(crate::workspace_launch::provisioner(&state))
    .with_process_host(Arc::new(state.processes.clone()))
    .with_max_provider_retries(state.max_provider_retries)
    .with_default_model(base_model_id.clone())
    .with_available_models(state.available_model_ids())
    .with_provider_resolver({
        let state = subagent_provider_state.clone();
        let roots = file_roots.clone();
        move |model_id| {
            state
                .model_is_available(model_id)
                .then(|| provider_for(&state, model_id, roots.as_ref()))
        }
    })
    .with_model_context_window_resolver({
        let state = state.clone();
        move |model_id| state.model_context_window(model_id)
    })
    .with_model_vision_resolver(crate::model_vision::vision_resolver(&state))
    .with_external_child_engine(crate::external_child_turn::is_external_child_model, {
        let state = state.clone();
        move |turn| crate::external_child_turn::run_external_child_turn(state.clone(), turn)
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
    .with_permission_mode(permission_mode)
    .with_workspace_provisioner(crate::workspace_launch::provisioner(&state))
    .with_process_host(Arc::new(state.processes.clone()))
    .with_max_provider_retries(state.max_provider_retries)
    .with_default_model(base_model_id.clone())
    .with_available_models(state.available_model_ids())
    .with_provider_resolver({
        let state = subagent_provider_state;
        let roots = file_roots.clone();
        move |model_id| {
            state
                .model_is_available(model_id)
                .then(|| provider_for(&state, model_id, roots.as_ref()))
        }
    })
    .with_model_context_window_resolver({
        let state = state.clone();
        move |model_id| state.model_context_window(model_id)
    })
    .with_model_vision_resolver(crate::model_vision::vision_resolver(&state))
    .with_external_child_engine(crate::external_child_turn::is_external_child_model, {
        let state = state.clone();
        move |turn| crate::external_child_turn::run_external_child_turn(state.clone(), turn)
    });
    tools.register(Arc::new(subagent_tool));
    tools.set_on_demand(on_demand.clone());
    // A Project Bot's agents are mahcode sessions, as its charter says.
    if matches!(state.db.get_bot_by_session_id(&session_id), Ok(Some(_))) {
        for name in crate::bot_catalog::BOT_DROPPED_TOOLS {
            tools.remove(name);
        }
    }

    crate::personal::access::tool::register(&mut tools, &state, Some(session_id));
    if let Some(policy) = &policy {
        crate::personal::native::restrict(&mut tools, policy, &state);
    }

    if let Some(allowed) = profile_tools.as_deref() {
        match filter_registry(&tools, Some(allowed), None, None) {
            Ok(filtered) => tools = filtered,
            Err(error) => {
                state
                    .active_cancellations
                    .write()
                    .expect("cancellation map lock poisoned")
                    .remove(&session_id);
                let error = format!("agent profile '{}': {error}", session_record.agent);
                fault_turn(&state, session_id, error);
                return;
            }
        }
    }

    let watchdog_finished = CancellationToken::new();
    // The watchdog's settings are a file a locked bot can write.
    let watched = session_record.parent_session_id.is_none()
        && !locked
        && policy.as_ref().is_none_or(|p| p.bot_turn.is_none());
    let watchdog_updates = if watched {
        Some(crate::watchdog_runtime::register_turn_updates(session_id, &workspace_root))
    } else {
        None
    };
    let watchdog_owner = watchdog_updates.as_ref().map(|updates| updates.owner);
    crate::watchdog_runtime::start_for_turn(
        watched,
        crate::watchdog_runtime::RootTurnWatchdog {
            state: state.clone(),
            session_id,
            workspace_root: workspace_root.clone(),
            model_id: base_model_id.clone(),
            runner_cancellation: cancel_token.clone(),
            turn_finished: watchdog_finished.clone(),
            updates: watchdog_updates,
        },
    );

    let bot = crate::engine_prompt::bot_prompt_context(&state, session_id);
    let personal = bot.as_ref().is_some_and(|bot| bot.personal.is_some());
    let system_instructions = if personal {
        // The charter says it all; the manager prompt is about delegating.
        format!(
            "{}{}",
            mahcode_agent::system_prompts::TEMP_FILES_NOTE,
            mahcode_agent::system_prompts::IMAGE_DISPLAY_NOTE
        )
    } else if bot.is_some() {
        mahcode_agent::system_prompts::bot_manager_system_prompt()
    } else {
        manager_system_prompt()
    };
    let bot_note = bot
        .map(|bot| format!("\n\n{}", crate::engine_prompt::format_bot_prompt_note(&bot, session_id)))
        .unwrap_or_default();
    let env_context = mahcode_agent::system_prompts::environment_context(
        &workspace_root,
        Some(&selected_model_id),
        Some(&session_id),
    );
    // Skills live outside a restricted session's folder.
    let selected_skills = match &policy {
        Some(p) if !p.allows(crate::personal::permissions::Permission::FilesElsewhere) => {
            String::new()
        }
        _ => skills.selected_context(&skill_selection_input),
    };
    let model_context_window = state.model_context_window(&base_model_id);
    let thinking = effort.map(|eff| {
        let budget_tokens = match eff.to_ascii_lowercase().as_str() {
            "low" => Some(2048),
            "medium" => Some(8192),
            "high" => Some(16384),
            "xhigh" | "max" => Some(32768),
            _ => None,
        };
        mahcode_provider::ThinkingConfig {
            budget_tokens,
            effort: Some(eff),
        }
    });
    let config = ContextConfig {
        system_prompt: Some(format!("{system_instructions}{bot_note}\n\n{env_context}{selected_skills}")),
        // The owner's instruction files are not a personal bot's to read.
        instruction_files: match &policy {
            Some(p) if !p.allows(crate::personal::permissions::Permission::Mahcode) => Vec::new(),
            _ => instruction_files(&workspace_root, false),
        },
        workspace_root: workspace_root.clone(),
        max_context_tokens: model_context_window.unwrap_or(usize::MAX),
        model: Some(normalized_model.clone()),
        thinking,
        inference_session_id,
    };
    let assembler = ContextAssembler::new(config)
        .with_messages(history)
        .with_supports_images(state.model_supports_images(&base_model_id));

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

    let persistence = live_persistence::LivePersistence::new(state.db.clone(), session_id);
    let observer = persistence.observer();
    let charge_observer = crate::charges_observer::charge_observer_for_model(
        Arc::clone(&state.db),
        session_id,
        base_model_id.clone(),
    );
    let observer: mahcode_agent::MessageObserver = {
        let persistence_observer = Arc::clone(&observer);
        Arc::new(move |message| {
            charge_observer(message);
            persistence_observer(message);
        })
    };
    let runner = SessionRunner::new(
        session,
        provider,
        tools,
        state.event_bus.clone(),
        assembler,
        RunnerConfig {
            max_provider_retries: state.max_provider_retries,
            permission_mode,
            ..RunnerConfig::default()
        },
    )
    .with_permission_service(state.permission_service.clone())
    .with_process_host(Some(Arc::new(state.processes.clone())))
    .with_message_observer(observer)
    .with_checkpoint_persister(persistence.checkpoint_persister())
    .with_sender_lookup({
        let db = Arc::clone(&state.db);
        Arc::new(move || crate::automated_messages::senders(&db, session_id))
    })
    .with_model_context_window(model_context_window)
    .with_compaction_provider_resolver({
        let state = state.clone();
        Arc::new(move |model_id| {
            state
                .model_is_available(model_id)
                .then_some(model_id)
                .filter(|model_id| !crate::utility_model::is_cli_model(model_id))
                .map(|model_id| provider_for(&state, model_id, file_roots.as_ref()))
        })
    });

    // --- 9. Run the turn -----------------------------------------------------
    let waiting_steers = crate::session_steer::waiting_for(&state, session_id);
    let mut runner = runner.with_waiting_steers(waiting_steers.clone());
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
                waiting: waiting_steers.clone(),
                forceable: true,
            },
        );
    let note = crate::bot_context_inject::attach_to_inputs(&state, session_id, note_anchor, &mut accepted_inputs);
    let turn_result = runner
        .run_turn_with_inputs(accepted_inputs, cancel_token, steer_rx)
        .await;
    watchdog_finished.cancel();
    waiting_steers.clear();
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
    crate::bot_context_inject::settle(&state, note, turn_result.is_ok());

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
                .finish_session_run(&session_id, SessionStatus::Idle, "cancelled");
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
                let _ =
                    state
                        .db
                        .finish_session_run(&session_id, SessionStatus::Idle, "input_required");
                let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
                    session_id,
                    status: SessionStatus::Idle,
                });
            }
            Err(error) => fault_turn(&state, session_id, error),
        },
        (Ok(_), Ok(())) => {
            crate::engine_migration::record_last_engine(&state, session_id, "native");
            let _ = state.event_bus.publish(SystemEvent::TurnCompleted {
                session_id,
                duration_ms: turn_start.elapsed().as_millis() as u64,
            });
            let _ = state
                .db
                .finish_session_run(&session_id, SessionStatus::Idle, "completed");
            let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
                session_id,
                status: SessionStatus::Idle,
            });
        }
        (turn_result, persist_result) => {
            let mut errors = Vec::new();
            if let Err(error) = turn_result {
                errors.push(outcome::explain(&base_model_id, error.to_string()));
            }
            if let Err(error) = persist_result {
                errors.push(format!("failed to persist turn results: {error}"));
            }
            fault_turn(&state, session_id, errors.join("; "));
        }
    }

    crate::watchdog_runtime::finish_root_turn(
        state.clone(),
        session_record.parent_session_id.is_none(),
        session_record.id,
        workspace_root.clone(),
        selected_model_id,
        watchdog_owner,
    );
}

#[cfg(test)]
#[path = "dispatch_tests.rs"]
mod dispatch_tests;

#[cfg(test)]
#[path = "dispatch_retry_tests.rs"]
mod dispatch_retry_tests;
