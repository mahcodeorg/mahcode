//! # `mahcode-server`
//!
//! Persistence layer and HTTP API for the `mahcode` agent harness.
//!
//! This crate delivers the centralized SQLite persistence engine
//! ([`Database`]) — durable WAL-mode storage for projects, sessions,
//! transcripts (messages + thinking traces + token usage), tool
//! invocations — plus the structured
//! [`ServerError`] type every server-layer failure funnels through.
//!
//! On top of persistence, this crate exposes:
//! - an Axum HTTP router ([`build_router`]) serving REST endpoints for
//!   projects, sessions, messages, JSONL transcripts, session
//!   cancellation, and the model/agent registry, driven by
//!   shared [`AppState`];
//! - a WebSocket event multiplexer ([`ws::ws_handler`]) streaming daemon
//!   events to connected clients;
//! - an embedded MCP debugger ([`mcp::mcp_handler`]) speaking JSON-RPC;
//! - structured transcript logging ([`TranscriptManager`]); and
//! - the daemon lifecycle ([`start_server`]) that binds the router,
//!   upgrades `/api/ws`, and mounts `/api/mcp`.

mod avatar3d;
mod api_auth;
pub(crate) mod scoped_tokens;
#[cfg(test)]
#[path = "scoped_tokens_tests.rs"]
mod scoped_tokens_tests;
pub mod relay;
pub mod relay_client;
pub mod relay_proto;
mod auth_throttle;
pub mod client_ip;
mod security_headers;
#[cfg(test)]
#[path = "api_auth_tests.rs"]
mod api_auth_tests;
#[cfg(test)]
#[path = "api_auth_relay_tests.rs"]
mod api_auth_relay_tests;
#[cfg(test)]
mod security_tests;
pub mod assets;
pub mod update_check;
pub(crate) mod automated_messages;
mod db_mailboxes;
mod git_watch;
mod mailbox;
mod mailbox_check;
mod mailbox_message;
#[cfg(test)]
mod mailbox_test_support;
#[cfg(test)]
mod mailbox_tests;
mod routes_mailbox;
mod privacy;
#[cfg(windows)]
mod open_file;
#[cfg(test)]
mod test_platform;
pub mod automation_describe;
pub mod automation_runner;
pub mod automation_schedule;
pub(crate) mod automation_approval;
pub mod automations;
mod native_mcp;
mod routes_mcp_status;
mod background_reaction;
mod external_steer;
pub(crate) mod browser_direct;
pub(crate) mod browser_direct_errors;
pub(crate) mod browser_pin;
pub mod child_control_tools;
pub(crate) mod child_tree;
pub mod cors;
#[cfg(test)]
#[path = "cors_tests.rs"]
mod cors_tests;
pub mod daemon;
pub mod db;
pub mod db_combine;
pub mod db_memories;
mod db_memories_types;
mod db_memory_reflections;
pub mod db_workspaces;
#[cfg(test)]
#[path = "db_workspaces_tests.rs"]
mod db_workspaces_tests;
pub mod db_migrations_bots;
pub mod personal;
pub mod db_bots;
pub mod bot_mcp_setup;
pub mod bot_compactor_split;
pub mod bot_compactor;
pub(crate) mod compaction_live;
pub mod bot_fork;
mod fork_copy;
#[cfg(test)]
#[path = "bot_fork_tests.rs"]
mod bot_fork_tests;
#[cfg(test)]
#[path = "fork_history_tests.rs"]
mod fork_history_tests;
pub(crate) mod bot_compactor_summary;
mod bot_context_size;
pub mod bot_quota_resume;
#[cfg(test)]
#[path = "bot_compactor_tests.rs"]
mod bot_compactor_tests;
#[cfg(test)]
#[path = "bot_compactor_progress_tests.rs"]
mod bot_compactor_progress_tests;
#[cfg(test)]
#[path = "bot_compactor_read_tests.rs"]
mod bot_compactor_read_tests;
#[cfg(test)]
#[path = "db_bots_tests.rs"]
mod db_bots_tests;
pub mod routes_bots;
mod routes_bot_context;
pub mod db_bot_context;
pub mod bot_context;
mod bot_context_age;
pub(crate) mod bot_context_edit;
mod bot_context_extract;
pub(crate) mod bot_context_inject;
mod bot_context_review;
mod bot_context_search;
mod bot_context_trigger;
pub(crate) mod bot_context_update;
mod mcp_bot_context_tools;
#[cfg(test)]
mod bot_context_test_support;
#[cfg(test)]
mod bot_context_flow_tests;
#[cfg(test)]
mod bot_context_api_tests;
#[cfg(test)]
mod bot_context_paging_tests;
#[cfg(test)]
mod bot_context_build_tests;
#[cfg(test)]
mod bot_context_trigger_tests;
#[cfg(test)]
mod bot_context_limit_tests;
#[cfg(test)]
mod bot_context_review_tests;
#[cfg(test)]
#[path = "routes_bots_tests.rs"]
pub(crate) mod routes_bots_tests;
#[cfg(test)]
#[path = "bot_prompt_tests.rs"]
mod bot_prompt_tests;
#[cfg(test)]
#[path = "project_bot_snapshot_tests.rs"]
mod project_bot_snapshot_tests;
#[cfg(test)]
#[path = "bot_schedule_tests.rs"]
mod bot_schedule_tests;
pub mod db_migrations_review;
pub mod db_review_notes;
pub mod db_usage;
#[cfg(test)]
mod db_review_notes_tests;
pub mod db_migrations_permissions;
#[cfg(test)]
#[path = "db_migrations_permissions_tests.rs"]
mod db_migrations_permissions_tests;
pub mod db_layouts;
#[cfg(test)]
#[path = "db_layouts_tests.rs"]
mod db_layouts_tests;
pub mod db_message_origin;
#[cfg(test)]
#[path = "db_message_origin_tests.rs"]
mod db_message_origin_tests;
pub mod message_origin;
#[cfg(test)]
#[path = "message_origin_tests.rs"]
mod message_origin_tests;
pub mod routes_ui_state;
mod utility_choice;
mod db_utility;
mod db_utility_memory;
mod routes_utility_models;
mod engine_connect;
mod engine_status;
mod routes_engine_status;
mod onboarding;
pub mod routes_modules;
mod routes_onboarding;
pub mod workspace_create;
mod workspace_launch;
#[cfg(test)]
mod workspace_launch_tests;
pub mod workspace_discovery;
#[cfg(test)]
#[path = "workspace_discovery_tests.rs"]
mod workspace_discovery_tests;
pub mod workspace_remove;
#[cfg(test)]
#[path = "workspace_lifecycle_tests.rs"]
mod workspace_lifecycle_tests;
pub mod routes_workspaces;
pub mod workspace_move;
pub(crate) mod workspace_events;
#[cfg(test)]
#[path = "workspace_move_tests.rs"]
mod workspace_move_tests;
pub mod routes_host;
#[cfg(test)]
#[path = "routes_host_tests.rs"]
mod routes_host_tests;
#[path = "db_recovery.rs"]
mod db_recovery;
pub mod dispatch;
pub mod dispatch_compact;
pub mod dispatch_external;
pub mod dispatch_handoff;
pub mod claude_auth;
pub mod claude_code_discovery;
pub mod claude_code_models_probe;
pub mod model_tiers;
pub mod codex_collab;
pub mod codex_discovery;
pub mod codex_stream;
pub mod codex_rollout;
pub mod codex_quota;
pub mod claude_stream;
pub mod external_child_turn;
pub mod external_events;
pub mod external_inline_subagents;
pub mod external_permissions;
#[cfg(test)]
#[path = "external_permissions_tests.rs"]
mod external_permissions_tests;
pub mod engine_prompt;
pub(crate) mod engine_bridge_summary;
pub(crate) mod claude_context_backfill;
pub(crate) mod engine_catch_up;
pub(crate) mod engine_checkpoint;
pub(crate) mod engine_first_message;
pub(crate) mod engine_switch;
#[cfg(test)]
mod summary_preservation_tests;
pub(crate) mod engine_migration;
pub mod migration_state;
pub mod handoff_state;
pub mod combine_state;
pub(crate) mod combine_input;
pub(crate) mod combine_reduce;
pub mod combine_summarizer;
pub mod combine_runner;
pub mod external_stream;
pub mod external_subagents;
pub mod external_turn;
pub(crate) mod cli_command;
pub(crate) mod windows_path;
pub mod antigravity_discovery;
pub mod antigravity_history;
pub mod antigravity_quota;
pub mod antigravity_quota_warmup;
pub(crate) mod antigravity_quota_cli;
pub mod opencode_quota;
pub mod usage_map;
pub mod usage_overview;
pub mod antigravity_tasks;
pub mod antigravity_followup;
pub mod claude_quota;
pub mod claude_tasks;
mod claude_wait;
pub mod session_attention;
#[cfg(test)]
#[path = "session_attention_tests.rs"]
mod session_attention_tests;
pub mod session_titler;
mod utility_model;
#[cfg(test)]
mod utility_queue_flow_tests;
mod routes_utility;
mod dispatch_provider;
pub mod error;
pub mod mcp;
pub mod mcp_permission_prompt;
#[cfg(test)]
#[path = "mcp_permission_prompt_tests.rs"]
mod mcp_permission_prompt_tests;
pub mod mcp_client;
pub mod mcp_tools;
mod project_lookup;
#[cfg(test)]
mod mcp_tools_tests;
mod mcp_send_message;
pub mod mcp_stream;
pub mod mcp_relay_tools;
pub mod mcp_automation_tools;
pub mod mcp_bot_tools;
#[cfg(test)]
#[path = "mcp_bot_tools_tests.rs"]
mod mcp_bot_tools_tests;
pub mod mcp_memory_tools;
pub mod memory_settings;
pub(crate) mod memory_tool;
pub mod model_cache;
pub mod model_stats;
mod model_stats_fetch;
mod model_vision;
pub mod permissions;
pub mod reflection;
pub mod reflection_scheduler;
pub mod process_registry;
mod process_signals;
mod process_wake;
mod session_wake;
mod bot_wait;
mod bot_catalog;
mod db_bot_wakes;
mod db_held_messages;
pub(crate) mod routes_processes;
pub(crate) mod charges_observer;
#[cfg(test)]
mod routes_processes_tests;
pub mod routes;
pub(crate) mod routes_migration;
pub(crate) mod routes_permissions;
pub mod routes_git;
pub mod files_index;
#[cfg(test)]
mod files_index_tests;
pub mod routes_files;
#[cfg(test)]
mod routes_files_tests;
pub mod routes_git_review;
#[cfg(test)]
mod routes_git_review_tests;
pub mod routes_git_commit;
#[cfg(test)]
mod routes_git_commit_tests;
pub mod gh_runner;
pub mod routes_git_pr;
#[cfg(test)]
mod routes_git_pr_tests;
pub mod routes_review_notes;
#[cfg(test)]
mod routes_review_notes_tests;
pub mod git_runner;
#[cfg(test)]
mod git_runner_tests;
pub mod routes_attachments;
mod routes_uploads;
mod received;
#[cfg(test)]
mod routes_attachments_tests;
pub(crate) mod routes_image_preview;
#[cfg(test)]
mod routes_image_preview_tests;
pub(crate) mod routes_terminals;
#[cfg(test)]
mod routes_terminals_tests;
mod routes_catalog;
mod project_path;
mod workspace_names;
mod routes_health;
mod routes_projects;
mod routes_project_patch;
#[cfg(test)]
mod routes_project_patch_tests;
mod routes_automations;
mod routes_memory;
pub(crate) mod routes_combine;
pub(crate) mod routes_quota_warmup;
pub(crate) mod routes_usage;
mod model_favorites;
#[cfg(test)]
mod model_favorites_tests;
mod session_launch;
mod session_steer;
mod session_stop;
mod held_messages;
pub mod quota_block;
mod turn_queue;
mod routes_relay;
pub(crate) mod telegram;
pub(crate) mod voice;
mod routes_session_meta;
mod session_delete;
pub mod session_fork;
#[cfg(test)]
#[path = "session_fork_tests.rs"]
mod session_fork_tests;
pub mod session_ttl;
pub mod terminals;
#[cfg(test)]
mod terminals_tests;
pub(crate) mod routes_session_api;
pub(crate) mod routes_web;
pub mod transcript;
pub mod web_provider;
pub(crate) mod web_tools;
mod watchdog_context;
mod watchdog_tools;
mod watchdog_runtime;
pub mod ws;
mod ws_events;
mod byte_queue;
mod ws_outbox;
mod ws_replies;

pub use daemon::{DaemonConfig, PidFile, default_data_dir, start_server};
pub use db::{
    Database, MessageRecord, ProjectRecord, SessionMessageStats, SessionRecord, ToolCallRecord,
};
pub(crate) use db_recovery::recover_interrupted_sessions;
pub use dispatch::dispatch_turn;
pub use dispatch_compact::dispatch_compact;
pub use error::ServerError;
pub use mcp::{
    JsonRpcRequest, JsonRpcResponse, handle_mcp_request, handle_mcp_request_streaming, mcp_handler,
};
pub use permissions::{PermissionCoordinator, PermissionPrompt};
pub use routes::{AppState, build_router};
pub use transcript::{TranscriptEntry, TranscriptManager};
pub use ws::{ClientCommand, ServerMessage, ws_handler};
pub use ws_outbox::{OutboxClosed, WsOutbox};

#[cfg(test)]
mod assets_tests;
#[cfg(test)]
mod automation_test_support;
#[cfg(all(test, unix, feature = "browser"))]
mod browser_direct_batch_tests;
#[cfg(test)]
mod browser_direct_tests;
#[cfg(all(test, unix, feature = "browser"))]
mod browser_direct_frame_tests;
#[cfg(all(test, unix, feature = "browser"))]
mod browser_direct_m8_tests;
#[cfg(test)]
mod browser_pin_tests;
#[cfg(test)]
mod child_control_tools_tests;
#[cfg(test)]
mod daemon_tests;
#[cfg(test)]
mod db_child_message_order_tests;
#[cfg(test)]
mod db_memories_tests;
#[cfg(test)]
mod db_tests;
#[cfg(test)]
mod engine_test_support;
#[cfg(test)]
mod dispatch_cancellation_tests;
#[cfg(test)]
mod dispatch_provider_tests;
#[cfg(test)]
mod lib_tests;
#[cfg(test)]
mod mcp_tests;
#[cfg(test)]
mod mcp_scoped_tests;
#[cfg(test)]
mod memory_settings_tests;
#[cfg(test)]
mod permissions_tests;
#[cfg(test)]
mod routes_mcp_status_tests;
#[cfg(test)]
mod routes_tests;
#[cfg(test)]
mod routes_web_tests;
#[cfg(test)]
mod transcript_tests;
#[cfg(test)]
mod wait_error_tests;
#[cfg(test)]
mod ws_tests;
