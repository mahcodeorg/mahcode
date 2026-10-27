//! Subagent parser and lifecycle manager.
//!
//! Implements agent profile discovery from YAML-frontmatter markdown files,
//! the [`AgentRegistry`], and the [`SubagentTool`] which spawns hierarchical
//! child sessions (foreground and background) following the OpenCode model.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tracing::{trace, warn};

use crate::context::{ContextAssembler, ContextConfig};
use crate::error::AgentError;
use crate::runner::{CancellationToken, RunnerConfig, SessionRunner};
use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError, ToolRegistry};
use mahcode_core::{EventBus, Session, SystemEvent, ToolResult};
use mahcode_provider::LlmProvider;
use serde_json::json;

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
        let (frontmatter, body) = split_frontmatter(content)?;

        let fm: AgentProfileFrontmatter =
            serde_yaml::from_str(frontmatter).map_err(|e| {
                AgentError::Serialization(format!("invalid agent profile frontmatter: {e}"))
            })?;

        let name = fm
            .name
            .ok_or_else(|| AgentError::Serialization("agent profile frontmatter missing 'name'".to_string()))?;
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
    /// Scans (in priority order, later entries override earlier ones):
    ///
    /// 1. `config_dir` (or `~/.config/mahcode/agents/*.md` when `None`)
    /// 2. `workspace_root/.opencode/agent/*.md`
    /// 3. `workspace_root/.mahcode/agents/*.md`
    ///
    /// Project-local profiles override global ones so per-workspace
    /// customization takes precedence. Directories that do not exist or
    /// files that fail to parse are skipped with a tracing warning.
    pub fn discover(workspace_root: &Path, config_dir: Option<&Path>) -> Self {
        let mut registry = Self::default();

        let global_dir = config_dir
            .map(PathBuf::from)
            .unwrap_or_else(|| default_config_dir().join("agents"));

        let search_dirs = [
            global_dir,
            workspace_root.join(".opencode").join("agent"),
            workspace_root.join(".mahcode").join("agents"),
        ];

        for dir in search_dirs {
            discover_dir(dir, &mut registry);
        }

        registry
    }

    /// Discover agent profiles from the standard agent directories and register
    /// core built-in profiles as a fallback.
    pub fn discover_with_builtins(workspace_root: &Path, config_dir: Option<&Path>) -> Self {
        let mut registry = Self::with_builtins();

        let global_dir = config_dir
            .map(PathBuf::from)
            .unwrap_or_else(|| default_config_dir().join("agents"));

        let search_dirs = [
            global_dir,
            workspace_root.join(".opencode").join("agent"),
            workspace_root.join(".mahcode").join("agents"),
        ];

        for dir in search_dirs {
            discover_dir(dir, &mut registry);
        }

        registry
    }

    /// Registry pre-populated with standard core profiles so subagents
    /// always work in any repository without manual setup.
    pub fn with_builtins() -> Self {
        let mut registry = Self::default();
        registry.register(AgentProfile {
            name: "coder".to_string(),
            description: "General software development and code implementation agent".to_string(),
            model: None,
            mode: None,
            tools: Some(vec![
                "read".to_string(),
                "write".to_string(),
                "edit".to_string(),
                "patch".to_string(),
                "shell".to_string(),
                "glob".to_string(),
                "grep".to_string(),
                "todo".to_string(),
            ]),
            system_prompt: "You are a professional software development agent. Write clean, idiomatic code, run commands to verify, and report results concisely.".to_string(),
        });
        registry.register(AgentProfile {
            name: "reviewer".to_string(),
            description: "Code review and quality audit agent".to_string(),
            model: None,
            mode: None,
            tools: Some(vec![
                "read".to_string(),
                "glob".to_string(),
                "grep".to_string(),
                "shell".to_string(),
            ]),
            system_prompt: "You are a rigorous code reviewer. Audit code against architectural standards, run tests via shell, and report specific findings.".to_string(),
        });
        registry.register(AgentProfile {
            name: "researcher".to_string(),
            description: "Exploration, file inspection, and codebase investigation agent".to_string(),
            model: None,
            mode: None,
            tools: Some(vec![
                "read".to_string(),
                "glob".to_string(),
                "grep".to_string(),
                "shell".to_string(),
            ]),
            system_prompt: "You are a codebase research agent. Locate relevant files, inspect patterns, and synthesize clear technical answers.".to_string(),
        });
        registry.register(AgentProfile {
            name: "general".to_string(),
            description: "General assistant for multi-step tasks and scripting".to_string(),
            model: None,
            mode: None,
            tools: None,
            system_prompt: "You are a versatile agent capable of executing shell commands and editing files to accomplish user goals.".to_string(),
        });
        registry.register(AgentProfile {
            name: "assistant".to_string(),
            description: "Default fallback assistant agent".to_string(),
            model: None,
            mode: None,
            tools: None,
            system_prompt: "You are an AI assistant. Execute the assigned task and report clear results.".to_string(),
        });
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

/// Default per-user config directory (`~/.config/mahcode`).
fn default_config_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(".config")
        .join("mahcode")
}

/// Read every `*.md` file in `dir`, parse it as an agent profile, and
/// register it into `registry`.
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

        match AgentProfile::parse_markdown(&content) {
            Ok(profile) => registry.register(profile),
            Err(e) => {
                warn!(path = %path.display(), error = %e, "failed to parse agent profile");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// SubagentTool
// ---------------------------------------------------------------------------

/// Tool invocation arguments for [`SubagentTool`].
#[derive(Debug, Deserialize)]
struct SubagentArgs {
    /// Specialized agent profile name.
    agent: String,
    /// Task description/instructions for the child agent.
    task: String,
    /// Execution mode: `"foreground"` or `"background"`. Defaults to `"foreground"`.
    #[serde(default = "default_mode")]
    mode: String,
}

fn default_mode() -> String {
    "foreground".to_string()
}

/// The `subagent` tool: spawns a hierarchical child agent session.
///
/// Operates in two modes:
///
/// - **Foreground** (default): runs the child [`SessionRunner`] synchronously
///   and returns the final completion text as the tool result.
/// - **Background**: spawns the child runner inside [`tokio::spawn`], returns
///   an immediate status JSON, and publishes a
///   [`SystemEvent::SubagentCompleted`] notification to the
///   [`EventBus`](mahcode_core::EventBus) when the child finishes.
pub struct SubagentTool {
    /// Discovered agent profiles.
    registry: AgentRegistry,
    /// LLM provider used by child sessions.
    provider: Arc<dyn LlmProvider>,
    /// Parent tool registry used to build filtered child registries.
    tools: ToolRegistry,
    /// Broadcast bus for lifecycle notifications.
    event_bus: EventBus,
    /// Workspace root used for child sessions.
    workspace_root: PathBuf,
}

impl SubagentTool {
    /// Create a new [`SubagentTool`].
    pub fn new(
        registry: AgentRegistry,
        provider: Arc<dyn LlmProvider>,
        tools: ToolRegistry,
        event_bus: EventBus,
        workspace_root: PathBuf,
    ) -> Self {
        Self {
            registry,
            provider,
            tools,
            event_bus,
            workspace_root,
        }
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
    ) -> SessionRunner {
        let context_config = ContextConfig {
            system_prompt: Some(profile.system_prompt.clone()),
            instruction_files: Vec::new(),
            workspace_root: self.workspace_root.clone(),
            max_context_tokens: UNLIMITED_CONTEXT_TOKENS,
            model: profile.model.clone(),
        };
        let context_assembler = ContextAssembler::new(context_config);

        SessionRunner::new(
            child_session,
            Arc::clone(&self.provider),
            child_tools,
            self.event_bus.clone(),
            context_assembler,
            RunnerConfig::default(),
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
        let mut runner = self.build_child_runner(profile, child_session, child_tools);

        let result = runner.run_turn(Some(task), cancel_token).await;

        match result {
            Ok(crate::runner::TurnResult::Completed {
                final_message, ..
            }) => Ok(ToolResult {
                call_id: call_id.to_string(),
                output: final_message.content,
                is_error: false,
            }),
            Ok(crate::runner::TurnResult::QuestionAsked { .. }) => {
                Err(ToolError::ExecutionFailed(
                    "subagent requested an interactive question".to_string(),
                ))
            }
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

        let provider = Arc::clone(&self.provider);
        let event_bus = self.event_bus.clone();
        let workspace_root = self.workspace_root.clone();
        let system_prompt = profile.system_prompt.clone();
        let model = profile.model.clone();
        let agent_name = profile.name.clone();

        let _ = self.event_bus.publish(SystemEvent::SubagentSpawned {
            parent_session_id,
            child_session_id,
            agent: agent_name.clone(),
        });

        tokio::spawn(async move {
            let context_config = ContextConfig {
                system_prompt: Some(system_prompt),
                instruction_files: Vec::new(),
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
                RunnerConfig::default(),
            );

            let result = runner.run_turn(Some(&task), CancellationToken::new()).await;

            let success = matches!(
                result,
                Ok(crate::runner::TurnResult::Completed { .. })
            );

            let _ = event_bus.publish(SystemEvent::SubagentCompleted {
                parent_session_id,
                child_session_id,
                success,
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
            .field("registry", &self.registry)
            .field("tools", &self.tools)
            .field("event_bus", &self.event_bus)
            .field("workspace_root", &self.workspace_root)
            .field("provider", &"<dyn LlmProvider>")
            .finish()
    }
}

impl AsyncTool for SubagentTool {
    fn name(&self) -> &str {
        "subagent"
    }

    fn description(&self) -> &str {
        "Spawns a hierarchical child agent session to perform a specialized task. Supports foreground (synchronous) and background (asynchronous) execution modes."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "agent": {
                    "type": "string",
                    "description": "Specialized agent profile name to invoke.",
                },
                "task": {
                    "type": "string",
                    "description": "Task description/instructions for the child agent.",
                },
                "mode": {
                    "type": "string",
                    "description": "Execution mode: \"foreground\" (default) or \"background\".",
                    "enum": ["foreground", "background"],
                    "default": "foreground",
                },
            },
            "required": ["agent", "task"],
            "additionalProperties": false,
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
                ToolError::InvalidArguments(format!("failed to parse subagent arguments: {e}"))
            })?;

            let mode = if args.mode == "background" {
                "background"
            } else {
                "foreground"
            };

            let profile = self
                .registry
                .get(&args.agent)
                .ok_or_else(|| ToolError::NotFound(format!("agent profile not found: {}", args.agent)))?;

            let child_session = Session::new(
                profile.name.clone(),
                "subagent",
                Some(ctx.session_id),
            );

            let allowed_tools = profile.tools.as_deref();
            let child_tools = self.build_child_registry(
                allowed_tools.map(|names| names.to_vec()).as_deref(),
            );

            match mode {
                "foreground" => {
                    // Share the parent's cancellation flag so cancelling the
                    // parent cancels the child.
                    let cancel_token = CancellationToken::shared(ctx.cancellation_flag.clone());
                    self.run_foreground(profile, &args.task, child_session, child_tools, cancel_token, call_id)
                        .await
                }
                "background" => {
                    self.run_background(profile, args.task, child_session, child_tools, call_id)
                }
                other => Err(ToolError::InvalidArguments(format!(
                    "unknown subagent mode: {other}",
                ))),
            }
        })
    }
}
