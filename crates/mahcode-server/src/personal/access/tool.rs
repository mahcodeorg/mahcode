//! `request_access`: offered to and accepted from a locked personal bot's own
//! chat only. It returns at once; the answer arrives later as a message.

use std::sync::Arc;

use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError, ToolRegistry};
use mahcode_core::{SessionId, ToolResult};
use serde_json::{Value, json};

use crate::AppState;
use crate::db_bots::BotRecord;
use crate::personal::{BotKind, permissions::Permission, policy_for};

use super::requests;

pub(crate) const NAME: &str = "request_access";
/// Added to a file tool's refusal of an outside path.
pub(crate) const HINT: &str =
    " If you need it, ask the owner with `request_access` (path, access, reason).";

/// The locked personal bot whose own chat `caller` is, outside turns that
/// answer another bot.
fn gate(state: &AppState, caller: SessionId) -> Option<BotRecord> {
    let bot = state.db.get_bot_by_session_id(&caller).ok().flatten()?;
    if bot.kind != BotKind::Personal {
        return None;
    }
    let policy = policy_for(&state.db, caller)?;
    let may = policy.bot_id == bot.id
        && policy.locked()
        && policy.bot_turn.is_none()
        && policy.allows(Permission::Files);
    may.then_some(bot)
}

pub(crate) fn may_ask(state: &AppState, caller: SessionId) -> bool {
    gate(state, caller).is_some()
}

/// Add the tool to the tools of `caller`, when it gets it.
pub(crate) fn register(tools: &mut ToolRegistry, state: &AppState, caller: Option<SessionId>) {
    if caller.is_some_and(|id| may_ask(state, id)) {
        tools.register(Arc::new(RequestAccessTool {
            state: state.clone(),
        }));
    }
}

struct RequestAccessTool {
    state: AppState,
}

impl AsyncTool for RequestAccessTool {
    fn name(&self) -> &str {
        NAME
    }

    fn description(&self) -> &str {
        "Ask the owner to let you use a folder outside your own (a file means its folder). Returns at once; the answer arrives later as a new message, so don't wait."
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Full path of the folder or file." },
                "access": { "type": "string", "enum": ["read", "write"], "description": "`write` means read and change." },
                "reason": { "type": "string", "description": "One sentence the owner reads: why you need it." },
            },
            "required": ["path", "access", "reason"],
        })
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        params: Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            let bot = gate(&self.state, ctx.session_id).ok_or_else(|| {
                ToolError::ExecutionFailed("Access can't be asked for here.".into())
            })?;
            let text = |key: &str| params.get(key).and_then(Value::as_str).unwrap_or_default();
            let write = match text("access") {
                "read" => false,
                "write" => true,
                _ => {
                    return Err(ToolError::InvalidArguments(
                        "`access` is \"read\" or \"write\"".into(),
                    ));
                }
            };
            let request = requests::ask(&self.state, &bot, text("path"), write, text("reason"))
                .map_err(ToolError::ExecutionFailed)?;
            Ok(ToolResult {
                call_id: call_id.to_string(),
                output: format!(
                    "Asked the owner for {}. You'll get a message here when they answer. Don't wait and don't ask again; finish what you can without it.",
                    request.path
                ),
                is_error: false,
                images: Vec::new(),
            })
        })
    }
}
