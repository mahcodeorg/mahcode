//! Data model and daemon access. Nothing here may depend on the UI framework.

pub mod actions;
pub mod activity;
pub mod activity_args;
#[cfg(test)]
mod activity_args_tests;
#[cfg(test)]
mod activity_tests;
pub mod answer;
#[cfg(test)]
mod answer_tests;
pub mod api;
pub mod api_processes;
pub mod app_id;
#[cfg(test)]
mod app_id_tests;
pub mod app_prefs;
pub mod attached_session;
pub mod attachments;
pub mod auth;
pub mod automations;
pub mod cards;
pub mod child_event_log;
pub mod commands;
#[cfg(test)]
mod commands_tests;
pub mod compaction;
#[cfg(test)]
mod compaction_tests;
pub mod composer_attachments;
pub mod composer_prepare;
pub mod context;
#[cfg(test)]
mod context_tests;
pub mod create;
pub mod diff;
pub mod git;
pub mod handoff;
pub mod layout;
pub mod legacy_servers;
pub mod mail;
pub mod mentions;
#[cfg(test)]
mod mentions_tests;
pub mod model_label;
pub mod onboarding;
pub mod outbox;
pub mod overview;
pub mod permissions;
pub mod picker;
#[cfg(test)]
mod picker_tests;
pub mod pictures;
pub mod probes;
pub mod processes;
pub mod prompt_history;
#[cfg(test)]
mod prompt_history_tests;
pub mod push;
pub mod qr_scan;
pub mod rail;
pub mod relay;
pub mod rows;
pub mod server_rows;
pub mod servers;
#[cfg(test)]
mod servers_tests;
pub mod session_actions;
pub mod session_card;
pub mod settings;
pub mod sidebar;
pub mod socket;
pub mod source;
pub mod status_bar;
pub mod steps;
pub mod store;
pub mod subagent;
pub mod telemetry;
pub mod tool_label;
#[cfg(test)]
mod tool_label_tests;
pub mod transcript;
pub mod types;
pub mod uploads;
pub mod wire;

#[cfg(test)]
mod api_tests;
#[cfg(test)]
mod cards_tests;
#[cfg(test)]
mod rows_tests;
#[cfg(test)]
mod transcript_tests;
