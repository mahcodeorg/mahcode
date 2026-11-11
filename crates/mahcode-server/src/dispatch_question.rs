//! Construction and recovery of question-request events.

use mahcode_core::{MessageId, QuestionOption as EventQuestionOption, SessionId, SystemEvent, ToolCall};
use mahcode_tools::question::{QuestionArgs, QuestionOption};

use crate::db::ToolCallRecord;

pub(crate) fn question_requested_event(
    session_id: SessionId,
    message_id: MessageId,
    call: ToolCall,
) -> Result<SystemEvent, String> {
    let args: QuestionArgs = serde_json::from_value(call.arguments)
        .map_err(|error| format!("invalid question tool arguments: {error}"))?;
    if args.options.len() < 2 {
        return Err("question tool must provide at least two options".to_string());
    }
    let options = args
        .options
        .into_iter()
        .map(|option| match option {
            QuestionOption::Label(label) => EventQuestionOption {
                label,
                description: String::new(),
                recommended: false,
            },
            QuestionOption::Detailed {
                label,
                description,
                recommended,
            } => EventQuestionOption {
                label,
                description,
                recommended,
            },
        })
        .collect();
    Ok(SystemEvent::QuestionRequested {
        session_id,
        message_id,
        call_id: call.id,
        question: args.question,
        options,
        multi: args.is_multi_select.unwrap_or(false),
    })
}

pub(crate) fn event_from_pending_question(
    session_id: SessionId,
    record: ToolCallRecord,
) -> Result<SystemEvent, String> {
    let message_id = record
        .message_id
        .ok_or_else(|| "pending question has no assistant message id".to_string())?;
    let prefix = format!("{message_id}:");
    let call_id = record
        .id
        .strip_prefix(&prefix)
        .ok_or_else(|| "pending question has an invalid tool call id".to_string())?;
    question_requested_event(
        session_id,
        message_id,
        ToolCall {
            id: call_id.to_string(),
            name: record.tool_name,
            arguments: record.arguments,
        },
    )
}
