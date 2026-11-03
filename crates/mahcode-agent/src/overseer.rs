//! Overseer engine: a user-programmable meta-supervisor for agent sessions.
//!
//! The Overseer runs above the session manager in ephemeral background
//! tasks. User-defined recipes such as `watcher.md` and `onstop.md` are parsed
//! from markdown with YAML frontmatter and evaluated against a session
//! transcript. The retired `compact.md` recipe is not loaded. Every run
//! produces a structured
//! [`OverseerRunRecord`] and publishes [`SystemEvent`]s to the
//! [`EventBus`](mahcode_core::EventBus) for observability.
//!
//! # Recipes
//!
//! A recipe is a `<name>.md` file stored in
//! `<workspace>/.mahcode/overseer/` with YAML frontmatter:
//
//! ```markdown
//! ---
//! name: watcher
//! frequency:
//!   messages: 30
//! context_window: 20
//! model: claude-3-5-sonnet
//! tools:
//!   - send_message
//! ---
//! You are the watcher overseer...
//! ```
//!
//! Everything after the closing `---` fence is the `prompt` — the system
//! instruction fed to the model alongside the most recent
//! `context_window` session messages.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;
use tracing::warn;
use uuid::Uuid;

use crate::error::AgentError;
use crate::runner::CancellationToken;
use crate::system_prompts::{
    DEFAULT_OVERSEER_PROMPT, ONSTOP_OVERSEER_PROMPT, WATCHER_OVERSEER_PROMPT,
};
use mahcode_core::tool::{ToolContext, ToolError, ToolRegistry};
use mahcode_core::{EventBus, Message, Session, SessionId, SystemEvent, ToolCall, ToolDefinition};
use mahcode_provider::{CompletionRequest, LlmProvider, StreamAccumulator};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// Default number of recent messages an overseer recipe digests.
const DEFAULT_CONTEXT_WINDOW: usize = 20;

/// Model used when a recipe does not specify one.
const DEFAULT_OVERSEER_MODEL: &str = "mahcode-overseer";

/// Maximum number of run records kept in the in-memory ring buffer.
const RUN_HISTORY_CAPACITY: usize = 1_000;

/// Maximum provider turns in one overseer evaluation, including the final
/// answer turn. This bounds recipes that repeatedly request more tools.
const MAX_OVERSEER_STEPS: usize = 8;

// ---------------------------------------------------------------------------
// OverseerFrequency
// ---------------------------------------------------------------------------

/// How often a recipe is evaluated.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverseerFrequency {
    /// Evaluate every N messages (watcher-style trigger).
    pub messages: Option<usize>,
    /// Evaluate every N seconds (interval-style trigger).
    pub interval_seconds: Option<u64>,
}

// ---------------------------------------------------------------------------
// OverseerRecipe
// ---------------------------------------------------------------------------

/// A user-programmable overseer recipe parsed from markdown with YAML
/// frontmatter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverseerRecipe {
    /// Recipe name, used as the lookup key (e.g. `"watcher"`).
    pub name: String,
    /// Optional trigger frequency.
    pub frequency: Option<OverseerFrequency>,
    /// Number of recent messages to digest, defaults to 20.
    #[serde(default = "default_context_window")]
    pub context_window: usize,
    /// Model to invoke for this recipe, defaults to the engine default.
    pub model: Option<String>,
    /// Tool names the recipe is authorized to execute.
    #[serde(default)]
    pub tools: Vec<String>,
    /// Markdown body after the YAML frontmatter: the system instruction.
    pub prompt: String,
}

fn default_context_window() -> usize {
    DEFAULT_CONTEXT_WINDOW
}

/// Auxiliary frontmatter shape parsed from YAML.
#[derive(Debug, Deserialize)]
struct OverseerRecipeFrontmatter {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    frequency: Option<OverseerFrequency>,
    #[serde(default = "default_context_window")]
    context_window: usize,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    tools: Option<Vec<String>>,
}

impl OverseerRecipe {
    /// Parse an overseer recipe from markdown content with YAML frontmatter.
    ///
    /// `name` is the recipe name used when the frontmatter omits one;
    /// everything after the closing `---` fence is the `prompt`.
    pub fn parse_markdown(name: &str, content: &str) -> Result<Self, AgentError> {
        let (frontmatter, body) = split_frontmatter(content)?;

        let fm: OverseerRecipeFrontmatter = serde_yaml::from_str(frontmatter).map_err(|e| {
            AgentError::Serialization(format!("invalid overseer recipe frontmatter: {e}"))
        })?;

        let prompt = body.trim_start().to_string();
        if prompt.is_empty() {
            return Err(AgentError::Serialization(format!(
                "overseer recipe '{name}' has an empty prompt body"
            )));
        }

        Ok(Self {
            name: fm.name.unwrap_or_else(|| name.to_string()),
            frequency: fm.frequency,
            context_window: fm.context_window,
            model: fm.model,
            tools: fm.tools.unwrap_or_default(),
            prompt,
        })
    }

    /// Default template for `watcher.md`: detects drift/stalls and pokes.
    pub fn watcher_template() -> Self {
        Self {
            name: "watcher".to_string(),
            frequency: Some(OverseerFrequency {
                messages: Some(30),
                interval_seconds: None,
            }),
            context_window: 20,
            model: None,
            tools: vec!["send_message".to_string()],
            prompt: WATCHER_OVERSEER_PROMPT.to_string(),
        }
    }

    /// Default template for `onstop.md`: recovers from stalls, idleness and
    /// post-compaction sessions.
    pub fn onstop_template() -> Self {
        Self {
            name: "onstop".to_string(),
            frequency: None,
            context_window: 25,
            model: None,
            tools: vec!["send_message".to_string(), "interrupt".to_string()],
            prompt: ONSTOP_OVERSEER_PROMPT.to_string(),
        }
    }

    /// Serialize this recipe to markdown with YAML frontmatter.
    pub fn to_markdown(&self) -> String {
        let mut out = String::from("---\n");
        out.push_str(&format!("name: {}\n", self.name));
        if let Some(frequency) = &self.frequency {
            out.push_str("frequency:\n");
            if let Some(messages) = frequency.messages {
                out.push_str(&format!("  messages: {messages}\n"));
            }
            if let Some(interval_seconds) = frequency.interval_seconds {
                out.push_str(&format!("  interval_seconds: {interval_seconds}\n"));
            }
        }
        out.push_str(&format!("context_window: {}\n", self.context_window));
        if let Some(model) = &self.model {
            out.push_str(&format!("model: {model}\n"));
        }
        if !self.tools.is_empty() {
            out.push_str("tools:\n");
            for tool in &self.tools {
                out.push_str(&format!("  - {tool}\n"));
            }
        }
        out.push_str("---\n");
        out.push_str(&self.prompt);
        out
    }

    /// Ensure `<workspace>/.mahcode/overseer/<recipe_name>.md` exists,
    /// writing the default template when it does not.
    ///
    /// Returns the path to the recipe file.
    pub fn ensure_scaffolded(workspace_root: &Path, recipe_name: &str) -> std::io::Result<PathBuf> {
        if recipe_name == "compact" {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "compact is reserved for the context compactor",
            ));
        }

        let dir = workspace_root.join(".mahcode").join("overseer");
        std::fs::create_dir_all(&dir)?;

        let path = dir.join(format!("{recipe_name}.md"));
        if path.exists() {
            return Ok(path);
        }

        let template = match recipe_name {
            "watcher" => Self::watcher_template(),
            "onstop" => Self::onstop_template(),
            other => Self {
                name: other.to_string(),
                frequency: None,
                context_window: DEFAULT_CONTEXT_WINDOW,
                model: None,
                tools: Vec::new(),
                prompt: DEFAULT_OVERSEER_PROMPT.to_string(),
            },
        };

        std::fs::write(&path, template.to_markdown())?;
        Ok(path)
    }
}

// ---------------------------------------------------------------------------
// Frontmatter splitting
// ---------------------------------------------------------------------------

/// Split markdown content into `(frontmatter_yaml, body)`.
///
/// Returns an error when the content does not open with a `---\n` fence or
/// the fence is never closed.
fn split_frontmatter(content: &str) -> Result<(&str, &str), AgentError> {
    let rest = content.strip_prefix("---\n").ok_or_else(|| {
        AgentError::Serialization("overseer recipe is missing YAML frontmatter".to_string())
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
        "overseer recipe frontmatter is not terminated by a closing `---` fence".to_string(),
    ))
}

// ---------------------------------------------------------------------------
// OverseerRunRecord
// ---------------------------------------------------------------------------

/// Structured trace of a single overseer recipe evaluation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OverseerRunRecord {
    /// UUID v4 identifier of the run.
    pub id: String,
    /// Session the recipe ran against.
    pub session_id: SessionId,
    /// Recipe name that was evaluated.
    pub recipe: String,
    /// What triggered the run (e.g. `"message_count:30"`, `"onstop"`,
    /// `"post_compaction"`).
    pub trigger: String,
    /// Number of recent messages digested from the transcript.
    pub messages_digested: usize,
    /// Model reasoning trace produced during the run, if any.
    pub thinking: Option<String>,
    /// Human-readable description of the action taken.
    pub action_taken: String,
    /// Tool calls executed during the run, in order.
    pub tool_calls: Vec<ToolCall>,
    /// Wall-clock duration of the run in milliseconds.
    pub duration_ms: u64,
    /// When the run was created.
    pub created_at: DateTime<Utc>,
}

// ---------------------------------------------------------------------------
// OverseerConfig
// ---------------------------------------------------------------------------

/// Configuration for [`OverseerEngine`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverseerConfig {
    /// Whether the overseer is enabled.
    #[serde(default)]
    pub enabled: bool,
    /// Recipe names that are active. When empty, every loaded recipe is
    /// considered active.
    #[serde(default)]
    pub active_recipes: Vec<String>,
    /// Workspace root; recipes live in `<workspace>/.mahcode/overseer/`.
    pub workspace_root: PathBuf,
}

impl OverseerConfig {
    pub fn new(workspace_root: impl Into<PathBuf>) -> Self {
        Self {
            enabled: false,
            active_recipes: Vec::new(),
            workspace_root: workspace_root.into(),
        }
    }
}

// ---------------------------------------------------------------------------
// OverseerEngine
// ---------------------------------------------------------------------------

/// The overseer engine: loads recipes, evaluates them against sessions, and
/// records every run for debuggable inspection.
pub struct OverseerEngine {
    /// Overseer configuration.
    pub config: OverseerConfig,
    /// Loaded recipes keyed by name.
    recipes: HashMap<String, OverseerRecipe>,
    /// LLM provider used to evaluate recipes.
    provider: Arc<dyn LlmProvider>,
    /// Tool registry used to execute authorized tool calls.
    tools: ToolRegistry,
    /// Broadcast bus for observability events.
    event_bus: EventBus,
    /// In-memory ring buffer of run records for UI and debug inspection.
    run_history: Arc<RwLock<Vec<OverseerRunRecord>>>,
    /// Live sessions the background listener may evaluate recipes against.
    sessions: Arc<RwLock<HashMap<SessionId, Session>>>,
}

impl OverseerEngine {
    /// Create a new [`OverseerEngine`] with no recipes loaded.
    pub fn new(
        config: OverseerConfig,
        provider: Arc<dyn LlmProvider>,
        tools: ToolRegistry,
        event_bus: EventBus,
    ) -> Self {
        Self {
            config,
            recipes: HashMap::new(),
            provider,
            tools,
            event_bus,
            run_history: Arc::new(RwLock::new(Vec::new())),
            sessions: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Register a live session so the background listener can evaluate
    /// recipes against it when triggers fire.
    pub fn register_session(&self, session: Session) {
        self.sessions
            .write()
            .expect("overseer lock poisoned")
            .insert(session.id, session);
    }

    /// Forget a previously registered session.
    pub fn forget_session(&self, session_id: &SessionId) {
        self.sessions
            .write()
            .expect("overseer lock poisoned")
            .remove(session_id);
    }

    /// Look up a loaded recipe by name.
    pub fn recipe(&self, name: &str) -> Option<&OverseerRecipe> {
        self.recipes.get(name)
    }

    /// Load every `*.md` recipe from
    /// `<workspace>/.mahcode/overseer/`. When `active_recipes` is non-empty,
    /// only recipes listed there are loaded.
    pub fn load_recipes(&mut self) -> Result<(), AgentError> {
        let dir = self.config.workspace_root.join(".mahcode").join("overseer");
        if !dir.is_dir() {
            return Ok(());
        }

        let mut entries: Vec<_> = std::fs::read_dir(&dir)?
            .filter_map(|entry| entry.ok())
            .collect();
        entries.sort_by_key(|entry| entry.file_name());

        for entry in entries {
            let path = entry.path();
            if path.extension().and_then(|name| name.to_str()) != Some("md") {
                continue;
            }

            let name = match path.file_stem().and_then(|name| name.to_str()) {
                Some(name) => name.to_string(),
                None => continue,
            };

            // Older projects may still have the retired compact recipe. Leave
            // it in place, but don't load it as an Overseer recipe.
            if name == "compact" {
                continue;
            }

            if !self.config.active_recipes.is_empty() && !self.config.active_recipes.contains(&name)
            {
                continue;
            }

            let content = std::fs::read_to_string(&path)?;
            let recipe = OverseerRecipe::parse_markdown(&name, &content)?;
            self.recipes.insert(name, recipe);
        }

        Ok(())
    }

    /// Evaluate `recipe_name` against `session`.
    ///
    /// Digests the last `context_window` messages from `session.messages`,
    /// invokes the provider with `recipe.prompt` as the system instruction
    /// and the message slice, executes authorized tool calls against
    /// `self.tools`, records the run, and publishes
    /// [`SystemEvent::OverseerRunCompleted`].
    pub async fn evaluate_recipe(
        &self,
        session: &Session,
        recipe_name: &str,
        trigger: &str,
        cancel_token: CancellationToken,
    ) -> Result<OverseerRunRecord, AgentError> {
        if cancel_token.is_cancelled() {
            return Err(AgentError::Cancelled);
        }

        let recipe = self.recipes.get(recipe_name).ok_or_else(|| {
            AgentError::OverseerError(format!("recipe '{recipe_name}' is not loaded"))
        })?;

        let start = Instant::now();

        // Digest the last `context_window` messages from the transcript.
        let digest_start = session.messages.len().saturating_sub(recipe.context_window);
        let digested: Vec<Message> = session.messages[digest_start..].to_vec();

        // Build the completion request: recipe prompt as system
        // instruction followed by the digested transcript, restricted to
        // the tools the recipe is authorized to use.
        let mut request_messages = vec![Message::system(session.id, recipe.prompt.clone())];
        request_messages.extend(digested.iter().cloned());

        let model = recipe
            .model
            .as_deref()
            .unwrap_or(DEFAULT_OVERSEER_MODEL)
            .to_string();
        let mut request = CompletionRequest::new(model, request_messages);
        let authorized: Vec<ToolDefinition> = self
            .tools
            .list()
            .into_iter()
            .filter(|tool| recipe.tools.contains(&tool.name().to_string()))
            .map(|tool| tool.definition())
            .collect();
        request = request.with_tools(authorized);

        let mut executed: Vec<ToolCall> = Vec::new();
        let mut thinking_parts: Vec<String> = Vec::new();
        let mut completed = false;

        for step in 0..MAX_OVERSEER_STEPS {
            if cancel_token.is_cancelled() {
                return Err(AgentError::Cancelled);
            }

            let mut stream = self
                .provider
                .stream(&request)
                .await
                .map_err(AgentError::from)?;
            let mut accumulator = StreamAccumulator::new(session.id);

            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(AgentError::from)?;
                if cancel_token.is_cancelled() {
                    return Err(AgentError::Cancelled);
                }
                accumulator.process_chunk(chunk)?;
            }

            let assistant = accumulator.into_message();
            if let Some(thinking) = assistant.thinking.as_deref().filter(|s| !s.is_empty()) {
                thinking_parts.push(thinking.to_string());
            }

            if assistant.tool_calls.is_empty() {
                completed = true;
                break;
            }

            // Do not execute a final, unanswerable batch of side effects when
            // no provider turn remains to consume its results.
            if step + 1 == MAX_OVERSEER_STEPS {
                return Err(AgentError::OverseerError(format!(
                    "recipe '{recipe_name}' exceeded the {MAX_OVERSEER_STEPS}-step tool limit"
                )));
            }

            // Keep the assistant's tool request in context and return one
            // result message for every call, including rejected calls, so the
            // provider can make an informed follow-up decision.
            request.messages.push(assistant.clone());
            for call in &assistant.tool_calls {
                if !recipe.tools.contains(&call.name) {
                    request.messages.push(Message::tool(
                        session.id,
                        call.id.clone(),
                        format!(
                            "Tool '{}' is not authorized by recipe '{recipe_name}'.",
                            call.name
                        ),
                        true,
                    ));
                    continue;
                }

                let ctx = ToolContext {
                    session_id: session.id,
                    message_id: assistant.id,
                    workspace_dir: self.config.workspace_root.clone(),
                    cancellation_flag: cancel_token.flag(),
                    // Overseer recipes run without an interactive permission UI.
                    permission_service: None,
                    permission_prompt_session_id: None,
                };
                let result = match self.tools.execute(&ctx, call).await {
                    Ok(result) => result,
                    Err(ToolError::Cancelled) => return Err(AgentError::Cancelled),
                    Err(error) => mahcode_core::ToolResult {
                        call_id: call.id.clone(),
                        output: error.to_string(),
                        is_error: true,
                    },
                };
                if cancel_token.is_cancelled() {
                    return Err(AgentError::Cancelled);
                }
                executed.push(call.clone());
                request.messages.push(Message::tool(
                    session.id,
                    call.id.clone(),
                    result.output,
                    result.is_error,
                ));
            }
        }

        if !completed {
            return Err(AgentError::OverseerError(format!(
                "recipe '{recipe_name}' exceeded the {MAX_OVERSEER_STEPS}-step tool limit"
            )));
        }
        let thinking = if thinking_parts.is_empty() {
            None
        } else {
            Some(thinking_parts.join("\n"))
        };

        // Tool execution is restricted to calls explicitly allowed by the recipe.

        let action_taken = if executed.is_empty() {
            "none (on track)".to_string()
        } else {
            executed
                .iter()
                .map(|call| {
                    if call.name == "send_message" {
                        "send_message (poke)".to_string()
                    } else {
                        call.name.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        };

        let duration_ms = start.elapsed().as_millis() as u64;

        let record = OverseerRunRecord {
            id: Uuid::new_v4().to_string(),
            session_id: session.id,
            recipe: recipe_name.to_string(),
            trigger: trigger.to_string(),
            messages_digested: digested.len(),
            thinking,
            action_taken: action_taken.clone(),
            tool_calls: executed,
            duration_ms,
            created_at: Utc::now(),
        };

        {
            let mut history = self.run_history.write().expect("overseer lock poisoned");
            history.push(record.clone());
            while history.len() > RUN_HISTORY_CAPACITY {
                history.remove(0);
            }
        }

        let _ = self.event_bus.publish(SystemEvent::OverseerRunCompleted {
            session_id: session.id,
            recipe: recipe_name.to_string(),
            action_taken,
            duration_ms,
        });

        Ok(record)
    }

    /// Returns run records, optionally filtered by session. Records are
    /// returned oldest first.
    pub fn get_history(&self, session_id: Option<&SessionId>) -> Vec<OverseerRunRecord> {
        let history = self.run_history.read().expect("overseer lock poisoned");
        match session_id {
            Some(id) => history
                .iter()
                .filter(|record| record.session_id == *id)
                .cloned()
                .collect(),
            None => history.clone(),
        }
    }

    /// Start the background listener task.
    ///
    /// Subscribes to the event bus and reacts to lifecycle events:
    /// [`SystemEvent::TurnCompleted`] tracks per-session message counts for
    /// `watcher.md` frequency triggers, while
    /// [`SystemEvent::CompactionCompleted`], [`SystemEvent::SessionIdle`]
    /// and error events trigger `onstop.md` recovery evaluations.
    pub fn start_background_listener(
        self: Arc<Self>,
        cancel_token: CancellationToken,
    ) -> tokio::task::JoinHandle<()> {
        let mut rx = self.event_bus.subscribe();
        let message_counts: Arc<RwLock<HashMap<SessionId, usize>>> =
            Arc::new(RwLock::new(HashMap::new()));

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    biased;
                    // Cancel is polled on every iteration, so the listener
                    // exits promptly even when no broadcast events arrive.
                    _ = wait_until_cancelled(cancel_token.clone()) => break,
                    event = rx.recv() => match event {
                        Ok(event) => {
                            let engine = Arc::clone(&self);
                            let counts = Arc::clone(&message_counts);
                            if let Err(error) =
                                Self::handle_event(&engine, counts, event).await
                            {
                                warn!(error = %error, "overseer background listener event failed");
                            }
                        }
                        Err(RecvError::Lagged(_)) => continue,
                        Err(_) => break,
                    },
                }
            }
        })
    }

    /// Handle one observed [`SystemEvent`] in the background listener.
    async fn handle_event(
        engine: &OverseerEngine,
        message_counts: Arc<RwLock<HashMap<SessionId, usize>>>,
        event: SystemEvent,
    ) -> Result<(), AgentError> {
        if !engine.config.enabled {
            return Ok(());
        }

        match event {
            SystemEvent::TurnCompleted { session_id, .. } => {
                // Maintain a per-session message count from turn-completed
                // events now that the event carries duration instead of a
                // message count.
                let count = {
                    let mut counts = message_counts.write().expect("overseer lock poisoned");
                    let entry = counts.entry(session_id).or_insert(0);
                    *entry += 1;
                    *entry
                };

                let Some(recipe) = engine.recipes.get("watcher") else {
                    return Ok(());
                };
                let Some(frequency) = &recipe.frequency else {
                    return Ok(());
                };
                let Some(threshold) = frequency.messages else {
                    return Ok(());
                };
                if count < threshold {
                    return Ok(());
                }

                let session = engine
                    .sessions
                    .read()
                    .expect("overseer lock poisoned")
                    .get(&session_id)
                    .cloned();
                let Some(session) = session else {
                    return Ok(());
                };
                let trigger = format!("message_count:{count}");
                let _ = engine
                    .evaluate_recipe(&session, "watcher", &trigger, CancellationToken::new())
                    .await;
                Ok(())
            }
            SystemEvent::CompactionCompleted { session_id, .. } => {
                Self::trigger_onstop(engine, session_id, "post_compaction").await
            }
            SystemEvent::SessionIdle { session_id } => {
                Self::trigger_onstop(engine, session_id, "onstop").await
            }
            SystemEvent::ErrorOccurred {
                session_id: Some(session_id),
                ..
            } => Self::trigger_onstop(engine, session_id, "onstop").await,
            _ => Ok(()),
        }
    }

    /// Evaluate the `onstop` recipe against a registered session, if any.
    async fn trigger_onstop(
        engine: &OverseerEngine,
        session_id: SessionId,
        trigger: &str,
    ) -> Result<(), AgentError> {
        let Some(_recipe) = engine.recipes.get("onstop") else {
            return Ok(());
        };
        let session = engine
            .sessions
            .read()
            .expect("overseer lock poisoned")
            .get(&session_id)
            .cloned();
        let Some(session) = session else {
            return Ok(());
        };
        let _ = engine
            .evaluate_recipe(&session, "onstop", trigger, CancellationToken::new())
            .await;
        Ok(())
    }
}

/// Wait until `token` is cancelled, polling at a short interval so a
/// [`tokio::select!`] can wake on cancellation even when no broadcast
/// events arrive.
async fn wait_until_cancelled(token: CancellationToken) {
    while !token.is_cancelled() {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

impl std::fmt::Debug for OverseerEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OverseerEngine")
            .field("config", &self.config)
            .field("recipes", &self.recipes.keys().collect::<Vec<_>>())
            .field("provider", &"<dyn LlmProvider>")
            .field("tools", &self.tools)
            .field("event_bus", &self.event_bus)
            .field("run_history", &self.run_history)
            .finish()
    }
}
