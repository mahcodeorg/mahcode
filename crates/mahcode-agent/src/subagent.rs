//! Subagent parser and lifecycle manager.
//!
//! Implements agent profile discovery from YAML-frontmatter markdown files,
//! the [`AgentRegistry`], and the [`SubagentTool`] which spawns hierarchical
//! child sessions (foreground and background) following the OpenCode model.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tracing::{trace, warn};

use crate::context::{ContextAssembler, ContextConfig};
use crate::discovery::{agent_directories, instruction_files};
use crate::error::AgentError;
use crate::runner::{CancellationToken, RunnerConfig, SessionRunner};
use crate::system_prompts::subagent_system_prompt;
use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError, ToolRegistry};
use mahcode_core::{EventBus, Session, SystemEvent, ToolResult};
use mahcode_provider::LlmProvider;
use serde_json::json;

/// Durable report emitted when a background child session finishes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundSubagentResult {
    /// Parent session that should receive the report.
    pub parent_session_id: mahcode_core::SessionId,
    /// Completed child session.
    pub child_session_id: mahcode_core::SessionId,
    /// Profile name used for the child.
    pub agent: String,
    /// Whether the child completed successfully.
    pub success: bool,
    /// Final child output or a safe failure summary. Treat this as untrusted.
    pub summary: String,
}

/// Persistence boundary for background child reports.
///
/// Implementations should make storing the same child result idempotent so a
/// retried completion cannot create duplicate parent inbox entries.
pub trait BackgroundSubagentResultSink: Send + Sync {
    /// Durably store a completed child report for later parent delivery.
    fn store(&self, result: BackgroundSubagentResult) -> Result<(), String>;
}

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// "No limit" sentinel for `ContextConfig.max_context_tokens`: child
/// subagent sessions run with the full context budget.
const UNLIMITED_CONTEXT_TOKENS: usize = usize::MAX;

// ---------------------------------------------------------------------------
// AgentProfile
// ---------------------------------------------------------------------------

/// A specialized agent profile loaded from a markdown file with YAML
/// frontmatter.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentProfile {
    /// Agent name, used as the lookup key in [`AgentRegistry`].
    pub name: String,
    /// Human-readable description of the agent.
    pub description: String,
    /// Preferred model, when the profile specifies one.
    pub model: Option<String>,
    /// Execution mode hint (`"foreground"` or `"background"`).
    pub mode: Option<String>,
    /// Tool names the agent is allowed to use, when restricted.
    pub tools: Option<Vec<String>>,
    /// System prompt (the body of the markdown file).
    pub system_prompt: String,
}

impl AgentProfile {
    /// Parse an agent profile from markdown content with YAML frontmatter.
    ///
    /// Expected format:
    ///
    /// ```markdown
    /// ---
    /// name: rust-coder
    /// description: Writes idiomatic Rust code.
    /// model: claude-3-5-sonnet
    /// tools:
    ///   - read
    ///   - write
    /// ---
    /// You are an expert Rust engineer...
    /// ```
    ///
    /// The YAML block between the `---` fences supplies the profile fields;
    /// everything after the closing fence is the `system_prompt`. Optional
    /// fields (`model`, `mode`, `tools`) default to `None`.
    pub fn parse_markdown(content: &str) -> Result<Self, AgentError> {
        Self::parse_markdown_with_fallback_name(content, None)
    }

    /// Parse an agent profile from markdown content with YAML frontmatter,
    /// falling back to `fallback_name` (typically the file stem) when `name`
    /// is omitted from the frontmatter. If the content has no YAML frontmatter
    /// at all and `fallback_name` is supplied, the entire file is treated as
    /// the `system_prompt`.
    pub fn parse_markdown_with_fallback_name(
        content: &str,
        fallback_name: Option<&str>,
    ) -> Result<Self, AgentError> {
        let (frontmatter, body) = match split_frontmatter(content) {
            Ok(pair) => pair,
            Err(err) => {
                if let Some(name) = fallback_name {
                    return Ok(Self {
                        name: name.to_string(),
                        description: String::new(),
                        model: None,
                        mode: None,
                        tools: None,
                        system_prompt: content.trim().to_string(),
                    });
                }
                return Err(err);
            }
        };

        let fm: AgentProfileFrontmatter = serde_yaml::from_str(frontmatter).map_err(|e| {
            AgentError::Serialization(format!("invalid agent profile frontmatter: {e}"))
        })?;

        let name = fm
            .name
            .or_else(|| fallback_name.map(str::to_string))
            .ok_or_else(|| {
                AgentError::Serialization("agent profile frontmatter missing 'name'".to_string())
            })?;
        let description = fm.description.unwrap_or_default();
        let system_prompt = fm
            .system_prompt
            .unwrap_or_else(|| body.trim_start().to_string());

        Ok(Self {
            name,
            description,
            model: fm.model,
            mode: fm.mode,
            tools: fm.tools,
            system_prompt,
        })
    }
}

/// Auxiliary frontmatter shape parsed from YAML. Only `name` is required;
/// everything else defaults.
#[derive(Debug, Deserialize)]
struct AgentProfileFrontmatter {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    tools: Option<Vec<String>>,
    #[serde(default)]
    system_prompt: Option<String>,
}

/// Split markdown content into `(frontmatter_yaml, body)`.
///
/// Returns an error when the content does not open with a `---\n` fence or
/// the fence is never closed.
fn split_frontmatter(content: &str) -> Result<(&str, &str), AgentError> {
    let rest = content.strip_prefix("---\n").ok_or_else(|| {
        AgentError::Serialization("agent profile is missing YAML frontmatter".to_string())
    })?;

    // Search for a closing fence on its own line: `\n---\n`.
    let closing = "\n---\n";
    if let Some(pos) = rest.find(closing) {
        let frontmatter = &rest[..pos];
        let body = &rest[pos + closing.len()..];
        return Ok((frontmatter, body));
    }

    // Closing fence at the very end of the content: `\n---` (possibly with
    // a trailing newline).
    if let Some(pos) = rest.rfind("\n---") {
        let after = &rest[pos + 4..];
        if after.is_empty() || after == "\n" {
            let frontmatter = &rest[..pos];
            let body = after.trim_start_matches('\n');
            return Ok((frontmatter, body));
        }
    }

    Err(AgentError::Serialization(
        "agent profile frontmatter is not terminated by a closing `---` fence".to_string(),
    ))
}

// ---------------------------------------------------------------------------
// AgentRegistry
// ---------------------------------------------------------------------------

/// Registry of discovered [`AgentProfile`]s keyed by name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentRegistry {
    profiles: HashMap<String, AgentProfile>,
}

impl AgentRegistry {
    /// Discover agent profiles from the standard agent directories.
    ///
    /// Scans project `.mc`, project `.mahcode`, global Mahcode, project
    /// OpenCode, and global OpenCode directories in high-to-low precedence.
    /// The first valid definition for a name wins.
    pub fn discover(workspace_root: &Path, config_dir: Option<&Path>) -> Self {
        let mut registry = Self::default();
        for dir in agent_directories(workspace_root, config_dir) {
            discover_dir(dir, &mut registry);
        }

        registry
    }

    /// Look up a profile by name.
    pub fn get(&self, name: &str) -> Option<&AgentProfile> {
        self.profiles.get(name)
    }

    /// Register a profile, keyed by its [`AgentProfile::name`].
    pub fn register(&mut self, profile: AgentProfile) {
        let name = profile.name.clone();
        trace!(agent = %name, "registered agent profile");
        self.profiles.insert(name, profile);
    }

    /// Returns the number of registered profiles.
    pub fn len(&self) -> usize {
        self.profiles.len()
    }

    /// Returns `true` when no profiles are registered.
    pub fn is_empty(&self) -> bool {
        self.profiles.is_empty()
    }
}

/// Read every `*.md` file in `dir`, parse it as an agent profile, and
/// register it into `registry` if a higher-priority profile has not won.
fn discover_dir(dir: PathBuf, registry: &mut AgentRegistry) {
    if !dir.is_dir() {
        return;
    }

    let mut entries: Vec<_> = match std::fs::read_dir(&dir) {
        Ok(entries) => entries.filter_map(|e| e.ok()).collect(),
        Err(e) => {
            warn!(dir = %dir.display(), error = %e, "failed to read agent directory");
            return;
        }
    };
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("md") {
            continue;
        }

        let content = match std::fs::read_to_string(&path) {
            Ok(content) => content,
            Err(e) => {
                warn!(path = %path.display(), error = %e, "failed to read agent profile");
                continue;
            }
        };

        let stem = path.file_stem().and_then(|s| s.to_str());
        match AgentProfile::parse_markdown_with_fallback_name(&content, stem) {
            Ok(profile) => {
                if !registry.profiles.contains_key(&profile.name) {
                    registry.register(profile);
                }
            }
            Err(e) => {
                warn!(path = %path.display(), error = %e, "failed to parse agent profile");
            }
        }
    }
}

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

/// Tool invocation arguments for [`SubagentTool`] (`spawn_agent` / `subagent`).
///
/// Supports two flexible invocation patterns:
/// 1. File-based: `{ "path": ".mahcode/agents/coder.md", "prompt": "..." }`
/// 2. Named / on-the-fly: `{ "name": "coder", "model": "main", "prompt": "...", "system_prompt": "..." }`
///    (also accepts legacy aliases `agent` for `name` and `task` for `prompt`).
#[derive(Debug, Default, Deserialize)]
struct SubagentArgs {
    /// Optional path to a markdown file defining the agent's prompt/settings.
    #[serde(default)]
    path: Option<String>,
    /// Agent name (matches a discovered profile if present, or names an on-the-fly agent).
    #[serde(default)]
    name: Option<String>,
    /// Alias for `name`.
    #[serde(default)]
    agent: Option<String>,
    /// Task instructions / prompt for the spawned agent to execute.
    #[serde(default)]
    prompt: Option<String>,
    /// Alias for `prompt`.
    #[serde(default)]
    task: Option<String>,
    /// Optional system prompt / persona instructions when inventing an agent on the fly.
    #[serde(default)]
    system_prompt: Option<String>,
    /// Optional model identifier override for the spawned agent.
    #[serde(default)]
    model: Option<String>,
    /// Optional list of allowed tool names for the spawned agent.
    #[serde(default)]
    tools: Option<Vec<String>>,
    /// Execution mode: `"foreground"` or `"background"`. Defaults to `"foreground"`.
    #[serde(default = "default_mode")]
    mode: String,
}

fn default_mode() -> String {
    "foreground".to_string()
}

/// Spawns a hierarchical child agent session (`spawn_agent` / `subagent`).
///
/// If a matching profile is found (via `path` or in [`AgentRegistry`] by
/// `name`/`agent`), its initial settings (`system_prompt`, `model`, `tools`)
/// are loaded. If no predefined profile is found, an agent is synthesized on
/// the fly using the caller's `name`, `system_prompt`, `model` (falling back
/// to the parent session's active model), and `tools`.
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
}

type ProviderResolver = dyn Fn(&str) -> Option<Arc<dyn LlmProvider>> + Send + Sync;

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
            tools,
            event_bus,
            workspace_root,
            default_model: None,
            max_provider_retries: 10,
            available_models: HashSet::new(),
            result_sink: None,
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

    /// Persist background completion reports so the parent can consume them
    /// after the child finishes, including after a reconnect.
    pub fn with_result_sink(mut self, sink: Arc<dyn BackgroundSubagentResultSink>) -> Self {
        self.result_sink = Some(sink);
        self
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
            // 2. Look up by name in discovered profiles (`~/.config/mahcode/agents`,
            //    `.opencode/agent`, `.mahcode/agents`). If not found, synthesize
            //    an agent on the fly!
            if let Some(found) = self.registry.get(name) {
                found.clone()
            } else {
                AgentProfile {
                    name: name.to_string(),
                    description: format!("On-the-fly {name} agent"),
                    model: None,
                    mode: None,
                    tools: None,
                    system_prompt: subagent_system_prompt(Some(name)),
                }
            }
        } else {
            // 3. Anonymous on-the-fly agent when neither `path` nor `name` was supplied.
            AgentProfile {
                name: "agent".to_string(),
                description: "On-the-fly background/child agent".to_string(),
                model: None,
                mode: None,
                tools: None,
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
        if let Some(tools) = &args.tools {
            base_profile.tools = Some(tools.clone());
        }

        // Resolve model priority: explicit arg -> profile frontmatter -> parent session default_model.
        base_profile.model = normalize_model_id(args.model.as_deref())
            .or_else(|| normalize_model_id(base_profile.model.as_deref()))
            .or_else(|| self.default_model.clone());

        if let Some(model) = &base_profile.model {
            if !self.available_models.is_empty() && !self.available_models.contains(model) {
                return Err(ToolError::InvalidArguments(format!(
                    "subagent model '{model}' is not configured"
                )));
            }
        }

        Ok(base_profile)
    }

    /// Build a child [`ToolRegistry`] containing only the tools listed in
    /// `allowed` (by name). When `allowed` is `None`, every parent tool is
    /// included.
    fn build_child_registry(&self, allowed: Option<&[String]>) -> ToolRegistry {
        let mut child = ToolRegistry::new();
        match allowed {
            Some(names) => {
                for name in names {
                    if let Some(tool) = self.tools.get(name) {
                        child.register(tool);
                    } else {
                        trace!(tool = %name, "subagent: requested tool not found, skipping");
                    }
                }
            }
            None => {
                for tool in self.tools.list() {
                    child.register(tool);
                }
            }
        }
        child
    }

    /// Build a child [`SessionRunner`] for `profile` using `child_tools`.
    fn build_child_runner(
        &self,
        profile: &AgentProfile,
        child_session: Session,
        child_tools: ToolRegistry,
        provider: Arc<dyn LlmProvider>,
    ) -> SessionRunner {
        let context_config = ContextConfig {
            system_prompt: Some(profile.system_prompt.clone()),
            instruction_files: instruction_files(&self.workspace_root, true),
            workspace_root: self.workspace_root.clone(),
            max_context_tokens: UNLIMITED_CONTEXT_TOKENS,
            model: provider_model_name(profile.model.as_deref()),
        };
        let context_assembler = ContextAssembler::new(context_config);

        SessionRunner::new(
            child_session,
            provider,
            child_tools,
            self.event_bus.clone(),
            context_assembler,
            RunnerConfig {
                max_provider_retries: self.max_provider_retries,
                ..RunnerConfig::default()
            },
        )
    }

    /// Run the child agent synchronously and return its final completion text.
    async fn run_foreground(
        &self,
        profile: &AgentProfile,
        task: &str,
        child_session: Session,
        child_tools: ToolRegistry,
        cancel_token: CancellationToken,
        call_id: &str,
    ) -> Result<ToolResult, ToolError> {
        let child_session_id = child_session.id;
        let parent_session_id = child_session.parent_session_id;
        if let Some(parent_session_id) = parent_session_id {
            let _ = self.event_bus.publish(SystemEvent::SubagentSpawned {
                parent_session_id,
                child_session_id,
                agent: profile.name.clone(),
            });
        }

        let provider = self.provider_for_profile(profile)?;
        let mut runner = self.build_child_runner(profile, child_session, child_tools, provider);

        let result = runner.run_turn(Some(task), cancel_token).await;

        let success = matches!(result, Ok(crate::runner::TurnResult::Completed { .. }));
        let summary = match &result {
            Ok(crate::runner::TurnResult::Completed { final_message, .. }) => {
                Some(final_message.content.clone())
            }
            Ok(crate::runner::TurnResult::QuestionAsked { .. }) => Some(
                "The subagent requested interactive input, which is unavailable in this run."
                    .to_string(),
            ),
            Err(_) => {
                Some("The subagent failed. Inspect its child session for details.".to_string())
            }
        };
        if let Some(parent_session_id) = parent_session_id {
            let _ = self.event_bus.publish(SystemEvent::SubagentCompleted {
                parent_session_id,
                child_session_id,
                success,
                summary,
            });
        }

        match result {
            Ok(crate::runner::TurnResult::Completed { final_message, .. }) => Ok(ToolResult {
                call_id: call_id.to_string(),
                output: final_message.content,
                is_error: false,
            }),
            Ok(crate::runner::TurnResult::QuestionAsked { .. }) => Err(ToolError::ExecutionFailed(
                "subagent requested an interactive question".to_string(),
            )),
            Err(error) => Err(ToolError::ExecutionFailed(error.to_string())),
        }
    }

    /// Spawn the child agent in the background and return an immediate status.
    fn run_background(
        &self,
        profile: &AgentProfile,
        task: String,
        child_session: Session,
        child_tools: ToolRegistry,
        call_id: &str,
    ) -> Result<ToolResult, ToolError> {
        let child_session_id = child_session.id;
        let parent_session_id = child_session
            .parent_session_id
            .expect("child session must have a parent session id");

        let provider = self.provider_for_profile(profile)?;
        let event_bus = self.event_bus.clone();
        let result_sink = self.result_sink.clone();
        let workspace_root = self.workspace_root.clone();
        let system_prompt = profile.system_prompt.clone();
        let model = provider_model_name(profile.model.as_deref());
        let agent_name = profile.name.clone();
        let max_provider_retries = self.max_provider_retries;
        let child_instruction_files = instruction_files(&workspace_root, true);

        let _ = self.event_bus.publish(SystemEvent::SubagentSpawned {
            parent_session_id,
            child_session_id,
            agent: agent_name.clone(),
        });

        tokio::spawn(async move {
            let context_config = ContextConfig {
                system_prompt: Some(system_prompt),
                instruction_files: child_instruction_files,
                workspace_root,
                max_context_tokens: UNLIMITED_CONTEXT_TOKENS,
                model,
            };
            let context_assembler = ContextAssembler::new(context_config);
            let mut runner = SessionRunner::new(
                child_session,
                provider,
                child_tools,
                event_bus.clone(),
                context_assembler,
                RunnerConfig {
                    max_provider_retries,
                    ..RunnerConfig::default()
                },
            );

            let result = runner.run_turn(Some(&task), CancellationToken::new()).await;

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
                let report = BackgroundSubagentResult {
                    parent_session_id,
                    child_session_id,
                    agent: agent_name.clone(),
                    success,
                    summary: summary.clone(),
                };
                if let Err(error) = sink.store(report) {
                    warn!(
                        parent_session_id = %parent_session_id,
                        child_session_id = %child_session_id,
                        error = %error,
                        "failed to persist background subagent report",
                    );
                    let _ = event_bus.publish(SystemEvent::ErrorOccurred {
                        session_id: Some(parent_session_id),
                        message: "A background subagent finished, but its report could not be saved for later delivery.".to_string(),
                    });
                }
            }

            let _ = event_bus.publish(SystemEvent::SubagentCompleted {
                parent_session_id,
                child_session_id,
                success,
                summary: Some(summary),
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
        "Spawns an isolated child agent process. If a matching agent profile exists (by `path` or `name`/`agent`), its settings (`system_prompt`, `model`, `tools`) are used; otherwise an agent is synthesized on the fly using `name`, `model`, `system_prompt`, and `prompt`."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "description": "Agent name (matches a discovered profile if found, or names an on-the-fly agent).",
                },
                "agent": {
                    "type": "string",
                    "description": "Alias for `name`.",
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
                    "description": "Optional initial system prompt / persona instructions when inventing an agent on the fly.",
                },
                "model": {
                    "type": "string",
                    "description": "Model ID for the spawned agent (pass your current model unless the user requested a specific model).",
                },
                "tools": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional list of allowed tool names for the child agent.",
                },
                "mode": {
                    "type": "string",
                    "description": "Execution mode: \"foreground\" (default, waits and returns output) or \"background\" (async).",
                    "enum": ["foreground", "background"],
                    "default": "foreground",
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

            let mode = if args.mode == "background" {
                "background"
            } else {
                "foreground"
            };

            let profile = self.resolve_profile(&args)?;

            let child_session =
                Session::new(profile.name.clone(), "subagent", Some(ctx.session_id));

            let allowed_tools = profile.tools.as_deref();
            let child_tools =
                self.build_child_registry(allowed_tools.map(|names| names.to_vec()).as_deref());

            match mode {
                "foreground" => {
                    let cancel_token = CancellationToken::shared(ctx.cancellation_flag.clone());
                    self.run_foreground(
                        &profile,
                        &task,
                        child_session,
                        child_tools,
                        cancel_token,
                        call_id,
                    )
                    .await
                }
                "background" => {
                    self.run_background(&profile, task, child_session, child_tools, call_id)
                }
                other => Err(ToolError::InvalidArguments(format!(
                    "unknown subagent mode: {other}",
                ))),
            }
        })
    }
}
