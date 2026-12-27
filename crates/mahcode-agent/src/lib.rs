//! # `mahcode-agent`
//!
//! Session runner loop, context assembler, and subagent manager for the
//! `mahcode` agent harness.
//!
//! This crate turns a [`Session`](mahcode_core::Session) and its message
//! history into provider [`CompletionRequest`](mahcode_provider::CompletionRequest)s,
//! drives the step loop, manages child subagents, and coordinates context
//! compaction. It depends only on [`mahcode-core`], [`mahcode-tools`], and
//! [`mahcode-provider`] — never on a vendor SDK.

pub mod agent_registry;
pub mod agent_tool;
pub mod attribution;
pub mod child_control;
pub mod compaction_config;
pub mod compactor;
pub mod context;
pub mod context_size;
pub mod discovery;
pub mod error;
mod frontmatter;
pub mod handoff_config;
pub mod on_demand;
pub mod quota_window;
pub mod retry;
pub mod runner;
pub mod skill_tool;
pub mod steer_control;
pub mod subagent;
mod subagent_args;
mod subagent_companions;
pub mod subagent_workspace;

pub mod subagent_tool_policy;
pub mod summary_guard;
pub mod summary_request;
pub mod system_prompts;
mod tool_history;
pub mod utility;
pub mod utility_queue;
pub mod watchdog;
pub mod watchdog_config;

pub use agent_registry::{AgentInfo, AgentProfile, AgentRegistry};
pub use agent_tool::AgentTool;
pub use child_control::{
    ChildControlHandle, ChildControlRegistry, ChildControlResult, ChildRunOutcome,
    ChildRunSnapshot, ChildRunState, MAX_CHILD_INSPECTION_MESSAGES,
};
pub use compaction_config::{CompactionSettings, CompactionSettingsError};
pub use compactor::{CompactionResult, CompactionTrigger, CompactorConfig, ContextCompactor};
pub use discovery::{SkillInfo, SkillRegistry, instruction_files};
pub use error::AgentError;
pub use handoff_config::{HandoffSettings, HandoffSettingsError};
pub use retry::RetryPolicy;
pub use steer_control::WaitingSteers;
pub use runner::{
    CancellationToken, MessageObserver, PreparedSteerInput, RunnerConfig, SessionRunner,
    SteerInput, TurnResult,
};
pub use skill_tool::SkillTool;
pub use subagent_workspace::{ChildWorkspace, ChildWorkspaceProvisioner, ChildWorkspaceRequest, ChildWorkspaceTarget};
pub use subagent::{ExternalChildFuture, ExternalChildTurn, SubagentTool};
pub use watchdog::{WatchdogEvaluation, WatchdogEvaluationRequest, WatchdogEvaluator};
pub use watchdog_config::{WatchdogMode, WatchdogSettings, WatchdogSettingsError};

pub use mahcode_core::{Message, MessageId, Role, Session, SessionId, TokenUsage, ToolDefinition};

#[cfg(test)]
mod compactor_tests;
#[cfg(test)]
mod compactor_progress_tests;
#[cfg(test)]
mod context_tests;
#[cfg(test)]
mod lib_tests;
#[cfg(test)]
mod runner_tests;
#[cfg(test)]
mod subagent_tests;
#[cfg(test)]
mod summary_guard_tests;
#[cfg(test)]
mod system_prompts_tests;
