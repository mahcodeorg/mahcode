//! What a restricted session may do with mahcode's own tools.
//!
//! One check in front of every handler, whatever the transport: built in,
//! `POST /api/mcp`, or `mahcode mcp serve`. Unknown names are refused.

use std::path::Path;

use mahcode_core::SessionId;
use serde_json::{Map, Value};

use crate::AppState;

use super::permissions::Permission;
use super::policy::Policy;

/// What a mahcode tool needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Need {
    Nothing,
    Switch(Permission),
    Never,
}

/// Classify a mahcode tool by name.
pub(crate) fn need(name: &str) -> Need {
    use Permission::{Browser, Mahcode, Memory, Schedules};
    match name {
        // Its own person only; offered and accepted only when the bot is paired.
        "permission_prompt" | "bot_get" | "send_telegram" | "message_bot" | "tell_person"
        | "run_skill" | "avatar_animate" => {
            Need::Nothing
        }
        "bot_context_get" | "bot_context_search" | "bot_context_save" | "memory_search"
        | "memory_remember" => {
            Need::Switch(Memory)
        }
        "create_automation" | "list_automations" | "get_automation" | "update_automation"
        | "delete_automation" | "run_automation" | "preview_schedule" => Need::Switch(Schedules),
        "list_browsers" | "pin_browser" => Need::Switch(Browser),
        "search_sessions" | "get_session_logs" | "create_session" | "send_message"
        | "wait_for_session" | "wait_idle" | "get_session_status" | "set_session_ttl"
        | "stop_session" | "delete_session" | "get_models" | "list_projects"
        | "list_workspaces" | "create_workspace" | "delete_workspace" | "list_bots"
        | "bot_update" | "bot_compact" => Need::Switch(Mahcode),
        _ => Need::Never,
    }
}

/// Whether the session is offered `name` at all.
pub(crate) fn offers(policy: &Policy, name: &str) -> bool {
    match need(name) {
        Need::Nothing => true,
        Need::Switch(permission) => policy.allows(permission),
        Need::Never => false,
    }
}

fn off(permission: Permission) -> String {
    format!(
        "\"{}\" is switched off for this bot. Tell the person; they can switch it on in the bot's settings.",
        permission.label()
    )
}

const IN_BOT_TURN: &str = "Not available while answering another bot. Only your person's own message allows it; ask them with `tell_person`.";

fn text<'a>(arguments: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    arguments.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

/// Check one call of `caller` and narrow its arguments to what it may reach.
pub(crate) fn check(
    state: &AppState,
    caller: Option<SessionId>,
    name: &str,
    arguments: &mut Map<String, Value>,
) -> Result<(), String> {
    let Some(caller) = caller else { return Ok(()) };
    let Some(policy) = super::policy_for(&state.db, caller) else { return Ok(()) };
    match need(name) {
        Need::Never => return Err(format!("`{name}` is not available to this bot.")),
        Need::Switch(permission @ (Permission::Mahcode | Permission::Mcp))
            if policy.locked() =>
        {
            super::lock::blocks::BlockLog::new(state, &policy.bot_id)
                .record(name, permission.label());
            return Err(format!(
                "\"{}\" has no effect while this bot is locked to its folder. Only the owner can unlock it, in the mahcode app.",
                permission.label()
            ));
        }
        Need::Switch(permission) if !policy.allows(permission) => {
            return Err(match policy.bot_turn {
                Some(_) => IN_BOT_TURN.into(),
                None => off(permission),
            });
        }
        _ => {}
    }
    // What is remembered is read again by turns with more rights.
    if policy.bot_turn.is_some() && matches!(name, "bot_context_save" | "memory_remember") {
        return Err(IN_BOT_TURN.into());
    }
    let mahcode = policy.allows(Permission::Mahcode);
    match name {
        "bot_get" | "bot_context_get" | "bot_context_save" if !mahcode => {
            arguments.remove("session_id");
            arguments.insert("bot_id".into(), policy.bot_id.clone().into());
        }
        "memory_search" | "memory_remember" if !mahcode => {
            // Its own notes: the memories of its own project, nothing shared.
            arguments.remove("directory");
            let own = policy.bot_session.ok_or("this bot no longer exists")?;
            arguments.insert("session_id".into(), own.to_string().into());
            arguments.insert("scope".into(), "project".into());
        }
        // Schedules are always its own: a project automation would start an
        // unrestricted session.
        "create_automation" | "list_automations" => {
            arguments.insert("target_bot_id".into(), policy.bot_id.clone().into());
            arguments.insert("project_id".into(), policy.project_id.clone().into());
        }
        "get_automation" | "update_automation" | "delete_automation" | "run_automation" => {
            let id = text(arguments, "id").ok_or("`id` is required")?;
            let own = state
                .db
                .list_automations_for_bot(&policy.bot_id)
                .map_err(|e| e.to_string())?
                .iter()
                .any(|record| record.id == id);
            if !own {
                return Err("that schedule is not one of this bot's own".into());
            }
            // A bot's message may not change or fire what the person set up.
            if policy.bot_turn.is_some()
                && name != "get_automation"
                && !matches!(state.db.automation_limit(id), Ok(Some(_)))
            {
                return Err(IN_BOT_TURN.into());
            }
            if name == "update_automation" {
                arguments.remove("target_bot_id");
                arguments.remove("project_id");
            }
        }
        "create_session" => check_new_session(state, &policy, arguments)?,
        "send_message" => {
            // Another person's bot is reached with `message_bot` only, which
            // limits what the turn it starts may do.
            if let Some(target) = text(arguments, "session_id").and_then(|id| id.parse().ok())
                && super::policy_for(&state.db, target).is_some_and(|p| p.bot_id != policy.bot_id)
            {
                return Err("that is another personal bot: use `message_bot`".into());
            }
            if let Some(model) = text(arguments, "model") {
                check_model(state, &policy, model)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// A session this bot starts must not get more than the bot has.
fn check_new_session(
    state: &AppState,
    policy: &Policy,
    arguments: &mut Map<String, Value>,
) -> Result<(), String> {
    if !policy.allows(Permission::FilesElsewhere) {
        let folder = policy.folder.to_string_lossy().into_owned();
        if let Some(directory) = text(arguments, "directory")
            && std::fs::canonicalize(directory).ok() != std::fs::canonicalize(Path::new(&folder)).ok()
        {
            return Err(format!("this bot's sessions can only run in its own folder, {folder}"));
        }
        if arguments.get("workspace").is_some_and(|w| w.as_str() != Some("current")) {
            return Err("this bot's sessions can only use its own folder, not a workspace".into());
        }
        arguments.insert("directory".into(), folder.into());
    }
    let own_model = policy
        .bot_session
        .and_then(|id| state.db.get_session(&id).ok().flatten())
        .and_then(|session| session.selected_model);
    match text(arguments, "model") {
        Some(model) => check_model(state, policy, model)?,
        None => {
            if let Some(model) = own_model {
                arguments.insert("model".into(), model.into());
            }
        }
    }
    Ok(())
}

/// Refuse a model whose engine would leave a switched-off permission open
/// that the bot's own model does not.
fn check_model(state: &AppState, policy: &Policy, model: &str) -> Result<(), String> {
    let own = policy
        .bot_session
        .and_then(|id| state.db.get_session(&id).ok().flatten())
        .and_then(|session| session.selected_model);
    let own = super::engines::unenforced(own.as_deref(), &policy.permissions);
    let weaker = super::engines::unenforced(Some(model), &policy.permissions)
        .into_keys()
        .any(|key| !own.contains_key(key));
    if weaker {
        return Err(format!(
            "{model} cannot enforce this bot's switches. Use the bot's own model or an API model."
        ));
    }
    Ok(())
}
