//! Subagent parser and lifecycle manager.
//!
//! Implements agent profile discovery from Markdown and Codex TOML files,
//! the [`AgentRegistry`], and the [`SubagentTool`] which spawns hierarchical
//! child sessions (foreground and background) in a hierarchical model.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tracing::warn;

use crate::ChildControlRegistry;
use crate::agent_registry::{AgentProfile, AgentRegistry};
use crate::context::{ContextAssembler, ContextConfig};
use crate::discovery::instruction_files;
use crate::runner::{CancellationToken, RunnerConfig, SessionRunner};
use crate::system_prompts::{subagent_session_prompt, subagent_system_prompt};
#[path = "subagent_background_report.rs"]
mod background_report;
#[path = "subagent_control_runtime.rs"]
mod control_runtime;
#[path = "subagent_result_sink.rs"]
mod result_sink;
#[path = "subagent_external.rs"]
mod external;
pub use external::{ExternalChildFuture, ExternalChildTurn};
use crate::subagent_tool_policy::filter_registry;
use mahcode_core::tool::{
    AsyncTool, BoxFuture, ToolContext, ToolError, ToolPermissionService, ToolRegistry,
};
use mahcode_core::{EventBus, Session, SystemEvent, ToolResult};
use mahcode_provider::LlmProvider;
use result_sink::child_terminal_status;
use crate::subagent_workspace::{self as child_workspace, ChildWorkspace, ChildWorkspaceProvisioner};
pub use result_sink::{BackgroundSubagentResult, BackgroundSubagentResultSink};
use serde_json::json;

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// "No limit" sentinel for `ContextConfig.max_context_tokens`: child
/// subagent sessions run with the full context budget.
const UNLIMITED_CONTEXT_TOKENS: usize = usize::MAX;

// ---------------------------------------------------------------------------
// Model selection helpers
// ---------------------------------------------------------------------------

/// Treat empty / `"default"` / `"inherit"` values as unset (`None`).
fn normalize_model_id(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("default")
        || trimmed.eq_ignore_ascii_case("inherit")
    {
        return None;
    }
    Some(trimmed.to_string())
}

/// Convert a configured `provider/model-id` into the model name expected by
/// the provider client, matching the foreground child-runner behavior.
fn provider_model_name(model: Option<&str>) -> Option<String> {
    model.and_then(|model| {
        model
            .split_once('/')
            .map(|(_, model_name)| model_name.to_string())
    })
}

// ---------------------------------------------------------------------------
// SubagentTool / SpawnAgentTool
// ---------------------------------------------------------------------------

use crate::subagent_args::SubagentArgs;

/// Spawns a hierarchical child agent session (`spawn_agent` / `subagent`).
///
/// If a matching profile is found (via `path` or in [`AgentRegistry`] by
/// `name`/`agent`), its settings (`system_prompt`, `model`, `tools`) are loaded.
/// An unknown named profile fails unless the caller supplies a nonempty
/// `system_prompt`; anonymous calls remain supported.
pub struct SubagentTool {
    /// Tool registration name (`"subagent"` or `"spawn_agent"`).
    tool_name: &'static str,
    /// Discovered agent profiles.
    registry: AgentRegistry,
    /// LLM provider used by child sessions.
    provider: Arc<dyn LlmProvider>,
    /// Optional model-aware provider router supplied by the server. When set,
    /// child sessions use the provider for their configured model ID.
    provider_resolver: Option<Arc<ProviderResolver>>,
    model_context_window_resolver: Option<Arc<ModelContextWindowResolver>>,
    /// Whether a child model accepts image input; the provider-family
    /// heuristic answers when unset.
    model_vision_resolver: Option<Arc<ModelVisionResolver>>,
    /// Parent tool registry used to build filtered child registries.
    tools: ToolRegistry,
    /// Broadcast bus for lifecycle notifications.
    event_bus: EventBus,
    /// Workspace root used for child sessions.
    workspace_root: PathBuf,
    /// Active model inherited from the parent session when neither the call
    /// arguments nor the profile specify a concrete model.
    default_model: Option<String>,
    /// Maximum transient provider retries inherited by child sessions.
    max_provider_retries: usize,
    /// Configured model IDs allowed for explicit/profile child model choices.
    available_models: HashSet<String>,
    /// Optional durable inbox used for background completions.
    result_sink: Option<Arc<dyn BackgroundSubagentResultSink>>,
    /// Host-side permission broker inherited by child sessions.
    permission_service: Option<Arc<dyn ToolPermissionService>>,
    /// Effective permission mode inherited by child sessions.
    permission_mode: mahcode_core::PermissionMode,
    /// Host background-process registry inherited by child sessions.
    process_host: Option<Arc<dyn mahcode_core::ProcessHost>>,
    /// Optional runtime supervisor used by the server to expose live controls.
    child_controls: Option<ChildControlRegistry>,
    /// Host runner for child models served by external CLI engines.
    external_children: Option<Arc<external::ExternalChildEngine>>,
    /// Host hook that provisions workspaces for background children.
    workspace_provisioner: Option<Arc<dyn ChildWorkspaceProvisioner>>,
}

type ProviderResolver = dyn Fn(&str) -> Option<Arc<dyn LlmProvider>> + Send + Sync;
type ModelContextWindowResolver = dyn Fn(&str) -> Option<usize> + Send + Sync;
type ModelVisionResolver = dyn Fn(&str) -> bool + Send + Sync;

impl SubagentTool {
    /// Create a new [`SubagentTool`] named `"subagent"`.
    pub fn new(
        registry: AgentRegistry,
        provider: Arc<dyn LlmProvider>,
        tools: ToolRegistry,
        event_bus: EventBus,
        workspace_root: PathBuf,
    ) -> Self {
        Self {
            tool_name: "subagent",
            registry,
            provider,
            provider_resolver: None,
            model_context_window_resolver: None,
            model_vision_resolver: None,
            tools,
            event_bus,
            workspace_root,
            default_model: None,
            max_provider_retries: 10,
            available_models: HashSet::new(),
            result_sink: None,
            permission_service: None,
            permission_mode: mahcode_core::PermissionMode::FullAccess,
            process_host: None,
            child_controls: None,
            external_children: None,
            workspace_provisioner: None,
        }
    }

    /// Override the registered tool name (e.g. `"spawn_agent"`).
    pub fn with_tool_name(mut self, tool_name: &'static str) -> Self {
        self.tool_name = tool_name;
        self
    }

    /// Set the parent session's active model as the fallback model for
    /// spawned child agents.
    pub fn with_default_model(mut self, model: impl Into<String>) -> Self {
        let raw = model.into();
        self.default_model = normalize_model_id(Some(&raw));
        self
    }

    /// Set the transient provider retry limit inherited by child sessions.
    pub fn with_max_provider_retries(mut self, max_provider_retries: usize) -> Self {
        self.max_provider_retries = max_provider_retries;
        self
    }

    /// Set the effective permission mode inherited by child sessions.
    pub fn with_permission_mode(mut self, permission_mode: mahcode_core::PermissionMode) -> Self {
        self.permission_mode = permission_mode;
        self
    }

    /// Restrict explicit/profile model choices to configured model IDs.
    pub fn with_available_models(mut self, models: impl IntoIterator<Item = String>) -> Self {
        self.available_models = models.into_iter().collect();
        self
    }

    /// Route configured child model IDs to their matching provider. When the
    /// resolver is installed, unresolved explicit model IDs fail closed.
    pub fn with_provider_resolver(
        mut self,
        resolver: impl Fn(&str) -> Option<Arc<dyn LlmProvider>> + Send + Sync + 'static,
    ) -> Self {
        self.provider_resolver = Some(Arc::new(resolver));
        self
    }

    /// Resolve context-window metadata for the active child model.
    pub fn with_model_context_window_resolver(
        mut self,
        resolver: impl Fn(&str) -> Option<usize> + Send + Sync + 'static,
    ) -> Self {
        self.model_context_window_resolver = Some(Arc::new(resolver));
        self
    }

    /// Resolve whether the active child model accepts image input.
    pub fn with_model_vision_resolver(
        mut self,
        resolver: impl Fn(&str) -> bool + Send + Sync + 'static,
    ) -> Self {
        self.model_vision_resolver = Some(Arc::new(resolver));
        self
    }

    /// Persist background completion reports so the parent can consume them
    /// after the child finishes, including after a reconnect.
    pub fn with_result_sink(mut self, sink: Arc<dyn BackgroundSubagentResultSink>) -> Self {
        self.result_sink = Some(sink);
        self
    }

    /// Attach the host permission broker inherited by spawned child sessions.
    pub fn with_permission_service(
        mut self,
        permission_service: Arc<dyn ToolPermissionService>,
    ) -> Self {
        self.permission_service = Some(permission_service);
        self
    }

    /// Let background children run in a new or existing workspace.
    pub fn with_workspace_provisioner(mut self, p: Arc<dyn ChildWorkspaceProvisioner>) -> Self {
        self.workspace_provisioner = Some(p);
        self
    }

    /// Attach the host background-process registry inherited by children.
    pub fn with_process_host(mut self, host: Arc<dyn mahcode_core::ProcessHost>) -> Self {
        self.process_host = Some(host);
        self
    }

    /// Attach the server-owned child supervisor while preserving legacy
    /// behavior for harnesses that construct a subagent tool without one.
    pub fn with_child_control_registry(mut self, registry: ChildControlRegistry) -> Self {
        self.child_controls = Some(registry);
        self
    }

    fn place_child(&self, child_id: mahcode_core::SessionId, ws: Option<&ChildWorkspace>) {
        if let (Some(p), Some(ws)) = (&self.workspace_provisioner, ws)
            && let Err(error) = p.place_child(child_id, ws)
        {
            warn!(%child_id, %error, "failed to record child workspace placement");
        }
    }

    fn provider_for_profile(
        &self,
        profile: &AgentProfile,
    ) -> Result<Arc<dyn LlmProvider>, ToolError> {
        match (&self.provider_resolver, profile.model.as_deref()) {
            (Some(resolve), Some(model_id)) => resolve(model_id).ok_or_else(|| {
                ToolError::InvalidArguments(format!(
                    "no provider is available for configured subagent model '{model_id}'"
                ))
            }),
            _ => Ok(Arc::clone(&self.provider)),
        }
    }

    /// Resolve or synthesize an [`AgentProfile`] from the invocation arguments.
    fn resolve_profile(&self, args: &SubagentArgs) -> Result<AgentProfile, ToolError> {
        let requested_name = args
            .name
            .as_deref()
            .or(args.agent.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty());

        // 1. If `path` is specified, try loading the markdown profile from disk.
        let mut base_profile = if let Some(raw_path) = args
            .path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let candidate = Path::new(raw_path);
            let resolved = if candidate.is_absolute() {
                candidate.to_path_buf()
            } else {
                self.workspace_root.join(candidate)
            };
            let stem = resolved
                .file_stem()
                .and_then(|s| s.to_str())
                .or(requested_name)
                .unwrap_or("agent");
            match std::fs::read_to_string(&resolved) {
                Ok(content) => {
                    AgentProfile::parse_markdown_with_fallback_name(&content, Some(stem)).map_err(
                        |e| {
                            ToolError::InvalidArguments(format!(
                                "invalid agent file '{}': {e}",
                                resolved.display()
                            ))
                        },
                    )?
                }
                Err(e) => {
                    return Err(ToolError::NotFound(format!(
                        "agent file not found at '{}': {e}",
                        resolved.display()
                    )));
                }
            }
        } else if let Some(name) = requested_name {
            // Refresh disk discovery for every resolution so same-session
            // profile creation and edits are visible immediately.
            let refreshed = AgentRegistry::discover(&self.workspace_root, None);
            if let Some(found) = refreshed
                .get(name)
                .or_else(|| self.registry.get_registered(name))
            {
                found.clone()
            } else if args
                .system_prompt
                .as_deref()
                .is_some_and(|prompt| !prompt.trim().is_empty())
            {
                AgentProfile {
                    name: name.to_string(),
                    description: format!("Ad-hoc {name} agent"),
                    model: None,
                    mode: None,
                    tools: None,
                    disallowed_tools: None,
                    system_prompt: subagent_system_prompt(Some(name)),
                }
            } else {
                return Err(ToolError::NotFound(format!(
                    "agent profile '{name}' was not found; search with the agents tool and use a discovered canonical name, or provide a non-empty system_prompt to explicitly create an ad-hoc agent"
                )));
            }
        } else {
            // 3. Anonymous on-the-fly agent when neither `path` nor `name` was supplied.
            AgentProfile {
                name: "agent".to_string(),
                description: "On-the-fly background/child agent".to_string(),
                model: None,
                mode: None,
                tools: None,
                disallowed_tools: None,
                system_prompt: subagent_system_prompt(None),
            }
        };

        if let Some(name) = requested_name {
            base_profile.name = name.to_string();
        }
        if let Some(sys) = args
            .system_prompt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            base_profile.system_prompt = sys.to_string();
        }
        // Resolve model priority: explicit arg -> profile frontmatter -> parent session default_model.
        base_profile.model = normalize_model_id(args.model.as_deref())
            .or_else(|| normalize_model_id(base_profile.model.as_deref()))
            .or_else(|| self.default_model.clone());

        if let Some(model) = &base_profile.model {
            // `model#effort` selects an effort of a configured model.
            let base = mahcode_provider::model_registry::strip_effort_suffix(model);
            if !self.available_models.is_empty()
                && !self.available_models.contains(model)
                && !self.available_models.contains(base)
            {
                return Err(ToolError::InvalidArguments(format!(
                    "subagent model '{model}' is not configured"
                )));
            }
        }

        Ok(base_profile)
    }

    /// Build a child registry from parent tools, applying an optional allowlist
    /// and then a denylist. Names must resolve to a known Mahcode tool; failing
    /// closed avoids accidentally granting a broad tool set after a typo.
    fn build_child_registry(
        &self,
        profile_allowed: Option<&[String]>,
        requested_allowed: Option<&[String]>,
        denied: Option<&[String]>,
    ) -> Result<ToolRegistry, ToolError> {
        filter_registry(&self.tools, profile_allowed, requested_allowed, denied)
    }

    /// Build a child [`SessionRunner`] for `profile` using `child_tools`.
    fn build_child_runner(
        &self,
        profile: &AgentProfile,
        child_session: Session,
        child_tools: ToolRegistry,
        provider: Arc<dyn LlmProvider>,
        permission_mode: mahcode_core::PermissionMode,
    ) -> SessionRunner {
        self.build_child_runner_at(profile, child_session, child_tools, provider, permission_mode, &self.workspace_root)
    }

    /// [`Self::build_child_runner`] rooted at `root` (a child workspace).
    fn build_child_runner_at(
        &self,
        profile: &AgentProfile,
        child_session: Session,
        child_tools: ToolRegistry,
        provider: Arc<dyn LlmProvider>,
        permission_mode: mahcode_core::PermissionMode,
        root: &Path,
    ) -> SessionRunner {
        let child_session_id = child_session.id;
        let selected_model = profile.model.as_deref().or(self.default_model.as_deref());
        let context_window = selected_model.and_then(|model| {
            self.model_context_window_resolver
                .as_ref()
                .and_then(|resolve| resolve(model))
        });
        let context_config = ContextConfig {
            system_prompt: Some(subagent_session_prompt(
                &profile.system_prompt,
                root,
                profile.model.as_deref().or(self.default_model.as_deref()),
                Some(&child_session_id),
            )),
            instruction_files: instruction_files(root, true),
            workspace_root: root.to_path_buf(),
            max_context_tokens: context_window.unwrap_or(UNLIMITED_CONTEXT_TOKENS),
            model: provider_model_name(profile.model.as_deref()),
            thinking: None,
            inference_session_id: Some(mahcode_core::inference_session_id()),
        };
        let supports_images = selected_model.is_some_and(|model| match &self.model_vision_resolver {
            Some(resolve) => resolve(model),
            None => mahcode_provider::default_vision_for_model(model),
        });
        let context_assembler =
            ContextAssembler::new(context_config).with_supports_images(supports_images);

        let mut runner = SessionRunner::new(
            child_session,
            provider,
            child_tools,
            self.event_bus.clone(),
            context_assembler,
            RunnerConfig {
                max_provider_retries: self.max_provider_retries,
                permission_mode,
                ..RunnerConfig::default()
            },
        );
        if let Some(resolver) = &self.provider_resolver {
            let resolver = Arc::clone(resolver);
            runner = runner
                .with_compaction_provider_resolver(Arc::new(move |model_id| resolver(model_id)));
        }
        if let Some(sink) = &self.result_sink {
            let sink = Arc::clone(sink);
            runner = runner.with_checkpoint_persister(Arc::new(move |messages| {
                sink.store_child_checkpoint(child_session_id, messages)
            }));
        }
        runner = runner
            .with_model_context_window(context_window)
            .with_process_host(self.process_host.clone());
        match &self.permission_service {
            Some(service) => runner.with_permission_service(Arc::clone(service)),
            None => runner,
        }
    }

    /// Run the child agent synchronously and return its final completion text.
    #[allow(clippy::too_many_arguments)]
    async fn run_foreground(
        &self,
        profile: &AgentProfile,
        task: &str,
        child_session: Session,
        child_tools: ToolRegistry,
        cancel_token: CancellationToken,
        call_id: &str,
        permission_mode: mahcode_core::PermissionMode,
    ) -> Result<ToolResult, ToolError> {
        let child_session_id = child_session.id;
        let parent_session_id = child_session.parent_session_id;
        let display_name = child_session
            .title
            .as_deref()
            .unwrap_or(&profile.name)
            .to_string();
        if let Some(sink) = &self.result_sink
            && let Err(error) =
                sink.store_child_session_with_prompt(&child_session, profile.model.as_deref(), task)
        {
            warn!(
                child_session_id = %child_session_id,
                error = %error,
                "failed to persist foreground subagent session metadata",
            );
        }
        if let Some(parent_session_id) = parent_session_id {
            let _ = self.event_bus.publish(SystemEvent::SubagentSpawned {
                parent_session_id,
                child_session_id,
                call_id: Some(call_id.to_string()),
                agent: display_name,
                model_id: profile.model.clone(),
            });
        }

        let provider = self.provider_for_profile(profile)?;
        let runner = self.build_child_runner(profile, child_session.clone(), child_tools, provider, permission_mode);

        if let Some(registry) = &self.child_controls {
            let parent = parent_session_id.expect("child session has a parent");
            return control_runtime::run_foreground_registered(
                registry,
                parent,
                child_session,
                runner,
                task.to_string(),
                cancel_token,
                call_id,
                &profile.name,
                self.event_bus.clone(),
                self.result_sink.clone(),
            )
            .await;
        }

        let mut runner = runner;
        let result = runner.run_turn(Some(task), cancel_token).await;

        let success = matches!(result, Ok(crate::runner::TurnResult::Completed { .. }));
        if let Some(sink) = &self.result_sink {
            if let Err(error) = sink.store_child_transcript(child_session_id, runner.messages()) {
                warn!(
                    child_session_id = %child_session_id,
                    error = %error,
                    "failed to persist foreground subagent transcript",
                );
            }
            let cancelled = matches!(result, Err(crate::AgentError::Cancelled));
            let (status, outcome) = child_terminal_status(success, cancelled);
            if let Err(error) =
                sink.complete_child_session_with_outcome(child_session_id, status, outcome)
            {
                warn!(
                    child_session_id = %child_session_id,
                    error = %error,
                    "failed to persist foreground subagent completion status",
                );
            }
        }
        if let Some(parent_session_id) = parent_session_id {
            let _ = self.event_bus.publish(SystemEvent::SubagentCompleted {
                parent_session_id,
                child_session_id,
                success,
                // The actual child result returns through the foreground
                // tool result. Do not duplicate it in a parent-scoped event.
                summary: None,
            });
        }

        match result {
            Ok(crate::runner::TurnResult::Completed { final_message, .. }) => Ok(ToolResult {
                call_id: call_id.to_string(),
                output: final_message.content,
                is_error: false,
                images: Vec::new(),
            }),
            Ok(crate::runner::TurnResult::QuestionAsked { .. }) => Err(ToolError::ExecutionFailed(
                "subagent requested an interactive question".to_string(),
            )),
            Err(error) => Err(ToolError::ExecutionFailed(error.to_string())),
        }
    }

    /// Spawn the child agent in the background and return an immediate status.
    #[allow(clippy::too_many_arguments)]
    fn run_background(
        &self,
        profile: &AgentProfile,
        task: String,
        child_session: Session,
        child_tools: ToolRegistry,
        call_id: &str,
        permission_mode: mahcode_core::PermissionMode,
        root: Option<&Path>,
    ) -> Result<ToolResult, ToolError> {
        let root = root.unwrap_or(&self.workspace_root);
        let child_session_id = child_session.id;
        let parent_session_id = child_session
            .parent_session_id
            .expect("child session must have a parent session id");

        let provider = self.provider_for_profile(profile)?;
        let event_bus = self.event_bus.clone();
        let result_sink = self.result_sink.clone();
        let agent_name = profile.name.clone();
        let selected_model = profile.model.clone();
        let display_name = child_session
            .title
            .as_deref()
            .unwrap_or(&profile.name)
            .to_string();
        let child_session_metadata = child_session.clone();

        if let Some(registry) = &self.child_controls {
            let runner =
                self.build_child_runner_at(profile, child_session.clone(), child_tools, provider, permission_mode, root);
            return control_runtime::spawn_background_registered(
                registry,
                child_session,
                runner,
                task,
                call_id,
                display_name,
                agent_name,
                selected_model,
                event_bus,
                result_sink,
            );
        }

        if let Some(sink) = &result_sink
            && let Err(error) = sink.store_child_session_with_prompt(
                &child_session,
                selected_model.as_deref(),
                &task,
            )
        {
            warn!(
                parent_session_id = %parent_session_id,
                child_session_id = %child_session_id,
                error = %error,
                "failed to persist background subagent session metadata",
            );
            let _ = self.event_bus.publish(SystemEvent::ErrorOccurred {
                session_id: Some(parent_session_id),
                message:
                    "A background subagent started, but its session details could not be saved."
                        .to_string(),
            });
        }

        let _ = self.event_bus.publish(SystemEvent::SubagentSpawned {
            parent_session_id,
            child_session_id,
            call_id: Some(call_id.to_string()),
            agent: display_name,
            model_id: selected_model.clone(),
        });

        let mut runner =
            self.build_child_runner_at(profile, child_session.clone(), child_tools, provider, permission_mode, root);
        tokio::spawn(async move {
            let result = runner.run_turn(Some(&task), CancellationToken::new()).await;

            if let Some(sink) = &result_sink {
                // Retry metadata persistence before messages in case the
                // spawn-time write failed transiently.
                if let Err(error) = sink.store_child_session_with_prompt(
                    &child_session_metadata,
                    selected_model.as_deref(),
                    &task,
                ) {
                    warn!(
                        parent_session_id = %parent_session_id,
                        child_session_id = %child_session_id,
                        error = %error,
                        "failed to persist background subagent session metadata",
                    );
                }
                if let Err(error) = sink.store_child_transcript(child_session_id, runner.messages())
                {
                    warn!(
                        parent_session_id = %parent_session_id,
                        child_session_id = %child_session_id,
                        error = %error,
                        "failed to persist background subagent transcript",
                    );
                    let _ = event_bus.publish(SystemEvent::ErrorOccurred {
                        session_id: Some(parent_session_id),
                        message:
                            "A background subagent finished, but its transcript could not be saved."
                                .to_string(),
                    });
                }
            }

            let (success, summary) = match &result {
                Ok(crate::runner::TurnResult::Completed { final_message, .. }) => {
                    (true, final_message.content.clone())
                }
                Ok(crate::runner::TurnResult::QuestionAsked { .. }) => (
                    false,
                    "The subagent requested interactive input, which is unavailable in this run."
                        .to_string(),
                ),
                Err(_) => (
                    false,
                    "The subagent failed. Inspect its child session for details.".to_string(),
                ),
            };

            if let Some(sink) = result_sink {
                background_report::persist_background_completion(
                    sink,
                    event_bus.clone(),
                    parent_session_id,
                    child_session_id,
                    agent_name.clone(),
                    success,
                    summary,
                )
                .await;
            }

            let _ = event_bus.publish(SystemEvent::SubagentCompleted {
                parent_session_id,
                child_session_id,
                success,
                // Background reports are persisted for delivery into the
                // parent's next model context, not broadcast as a transcript
                // payload to the parent chat.
                summary: None,
            });

            if let Err(error) = result {
                warn!(
                    parent_session_id = %parent_session_id,
                    child_session_id = %child_session_id,
                    agent = %agent_name,
                    error = %error,
                    "subagent background child failed",
                );
            }
        });

        let status = serde_json::json!({
            "status": "spawned",
            "child_session_id": child_session_id.to_string(),
            "mode": "background",
        });

        Ok(ToolResult {
            call_id: call_id.to_string(),
            output: status.to_string(),
            is_error: false,
            images: Vec::new(),
        })
    }
}


impl std::fmt::Debug for SubagentTool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SubagentTool")
            .field("tool_name", &self.tool_name)
            .field("registry", &self.registry)
            .field("tools", &self.tools)
            .field("event_bus", &self.event_bus)
            .field("workspace_root", &self.workspace_root)
            .field("default_model", &self.default_model)
            .field("provider", &"<dyn LlmProvider>")
            .field("provider_resolver", &self.provider_resolver.is_some())
            .finish()
    }
}

impl AsyncTool for SubagentTool {
    fn name(&self) -> &str {
        self.tool_name
    }

    fn description(&self) -> &str {
        "Spawns an isolated child agent process. Search the `agents` tool first for named profiles and pass the discovered canonical name. Unknown names fail unless a non-empty `system_prompt` explicitly opts into an ad-hoc agent. Omit `model` to inherit the active parent model."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "description": "Canonical name from the `agents` tool. A missing name is rejected unless `system_prompt` explicitly opts into an ad-hoc agent.",
                },
                "agent": {
                    "type": "string",
                    "description": "Alias for `name`.",
                },
                "display_name": {
                    "type": "string",
                    "description": "Concise, human-readable label for this delegated task (for example, \"Todo List Builder\"). The parent agent should provide one for each spawned child; this label affects only the child session display and spawn event, never profile resolution or the child's instructions. If omitted or blank, the canonical profile name is used.",
                },
                "path": {
                    "type": "string",
                    "description": "Optional path to a markdown file with YAML frontmatter and prompt settings for the agent.",
                },
                "prompt": {
                    "type": "string",
                    "description": "Task instructions / prompt for the spawned agent to execute.",
                },
                "task": {
                    "type": "string",
                    "description": "Alias for `prompt`.",
                },
                "system_prompt": {
                    "type": "string",
                    "description": "A nonempty prompt explicitly opts an unknown named agent into ad-hoc execution.",
                },
                "model": {
                    "type": "string",
                    "description": "Optional configured model ID. Omit it to inherit the active parent model.",
                },
                "tools": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional array of allowed tool-name strings for the child agent (for example, [\"read\", \"write\"]). Omit it to use the profile/default tools; do not pass a single string.",
                },
                "mode": {
                    "type": "string",
                    "description": "Optional execution mode override: \"foreground\" (waits and returns output) or \"background\" (async). If omitted, use the agent profile's mode; profiles without a mode run foreground.",
                    "enum": ["foreground", "background"],
                },
                "workspace": {
                    "description": "Background mode only. Where the child runs: \"current\" (default, your directory), \"new\" (a fresh managed git worktree workspace) or {\"id\": \"<workspace id>\"} (an existing workspace of the same project). The child never gets more permissions than you have.",
                    "oneOf": [
                        { "type": "string", "enum": ["current", "new"] },
                        { "type": "object", "properties": { "id": { "type": "string" } }, "required": ["id"] },
                    ],
                },
            },
        })
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        params: serde_json::Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            let args: SubagentArgs = serde_json::from_value(params).map_err(|e| {
                ToolError::InvalidArguments(format!("failed to parse agent arguments: {e}"))
            })?;

            let task = args
                .prompt
                .as_deref()
                .or(args.task.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    ToolError::InvalidArguments(
                        "missing required `prompt` (or `task`) argument for spawned agent"
                            .to_string(),
                    )
                })?
                .to_string();

            let profile = self.resolve_profile(&args)?;
            // OpenCode profiles use `mode: primary|subagent|all`; only
            // foreground/background are execution modes here.
            let profile_mode = profile.mode.as_deref().filter(|m| matches!(*m, "foreground" | "background"));
            let mode = args.mode.as_deref().or(profile_mode).unwrap_or("foreground");

            let display_name = resolve_display_name(args.display_name.as_deref(), &profile.name);
            let child_session = build_child_session(&profile, &display_name, ctx.session_id);

            let child_tools = self.build_child_registry(
                profile.tools.as_deref(),
                args.tools.as_deref(),
                profile.disallowed_tools.as_deref(),
            )?;

            let effective_mode = self.permission_mode.restrict(ctx.permission_mode);
            let external = self.external_child_model(&profile);
            let placed = child_workspace::provision(
                self.workspace_provisioner.as_ref(),
                args.workspace.as_ref(),
                mode == "background" && external.is_none(),
                ctx.session_id,
                &display_name,
            )
            .await?;
            let child_id = child_session.id;
            match (mode, external) {
                ("foreground", Some(model)) => {
                    let cancel = CancellationToken::shared(ctx.cancellation_flag.clone());
                    self.run_external_foreground(&profile, model, &task, child_session, call_id, effective_mode, cancel).await
                }
                ("background", Some(model)) => {
                    self.run_external_background(&profile, model, task, child_session, call_id, effective_mode)
                }
                ("foreground", None) => {
                    let cancel_token = CancellationToken::shared(ctx.cancellation_flag.clone());
                    self.run_foreground(
                        &profile,
                        &task,
                        child_session,
                        child_tools,
                        cancel_token,
                        call_id,
                        effective_mode,
                    )
                    .await
                }
                ("background", None) => {
                    let root = placed.as_ref().map(|w| w.path.as_path());
                    let out = self.run_background(&profile, task, child_session, child_tools, call_id, effective_mode, root)?;
                    self.place_child(child_id, placed.as_ref());
                    Ok(out)
                }
                (other, _) => Err(ToolError::InvalidArguments(format!(
                    "unknown subagent mode: {other}",
                ))),
            }
        })
    }
}

fn resolve_display_name(requested: Option<&str>, profile_name: &str) -> String {
    let normalized = requested
        .unwrap_or_default()
        .chars()
        .filter(|ch| !ch.is_control())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if normalized.is_empty() {
        profile_name.to_string()
    } else {
        normalized
    }
}

fn build_child_session(
    profile: &AgentProfile,
    display_name: &str,
    parent: mahcode_core::SessionId,
) -> Session {
    let mut session = Session::new(profile.name.clone(), "subagent", Some(parent));
    session.title = Some(display_name.to_string());
    session
}

#[cfg(test)]
#[path = "subagent_display_name_internal_tests.rs"]
mod display_name_internal_tests;
