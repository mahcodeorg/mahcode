use mahcode_core::{Message, ToolCall, ToolResult};
use serde::Serialize;
use serde_json::Value;

const TEXT_TRUNCATION_MARKER: &str = "…[truncated]";

#[derive(Default)]
struct TruncationReport {
    omitted_entries: usize,
    omitted_fields: usize,
    omitted_text_chars: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChildInspectionTruncation {
    pub omitted_entries: usize,
    pub omitted_fields: usize,
    pub omitted_text_chars: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ChildInspectionMessage {
    #[serde(flatten)]
    pub message: Message,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncation: Option<ChildInspectionTruncation>,
}

impl TruncationReport {
    fn text(&mut self, original: &str, bounded: String) -> String {
        let original_chars = original.chars().count();
        let visible_chars = bounded
            .strip_suffix(TEXT_TRUNCATION_MARKER)
            .map_or_else(|| bounded.chars().count(), |prefix| prefix.chars().count());
        if visible_chars < original_chars {
            self.omitted_fields += 1;
            self.omitted_text_chars += original_chars - visible_chars;
        }
        bounded
    }

    fn is_empty(&self) -> bool {
        self.omitted_entries == 0 && self.omitted_fields == 0
    }

    fn into_metadata(self) -> Option<ChildInspectionTruncation> {
        (!self.is_empty()).then_some(ChildInspectionTruncation {
            omitted_entries: self.omitted_entries,
            omitted_fields: self.omitted_fields,
            omitted_text_chars: self.omitted_text_chars,
        })
    }
}

pub(super) fn bounded_message_projection(
    message: &Message,
    max_bytes: usize,
) -> Result<ChildInspectionMessage, String> {
    // Leave enough room for a single long assistant result when the caller
    // narrows `limit` to one. The server's final serializer still enforces the
    // overall 64 KiB response cap and can shorten unusually large projections.
    let text_limit = (max_bytes / 2).clamp(16, 48 * 1024);
    let projected = full_projection(message, text_limit);
    if serialized_len(&projected)? <= max_bytes {
        return Ok(projected);
    }

    // Preserve the message's full shape for tighter per-message budgets by
    // shrinking each text field together before resorting to dropping tool
    // calls/results. This matters when inspecting many messages at once: an
    // equal per-message share can be too small for the initial projection,
    // even though a compact projection of all fields would fit.
    let mut lower = 0;
    let mut upper = text_limit;
    let mut best_full = None;
    while lower <= upper {
        let candidate_limit = lower + (upper - lower) / 2;
        let candidate = full_projection(message, candidate_limit);
        if serialized_len(&candidate)? <= max_bytes {
            best_full = Some(candidate);
            lower = candidate_limit + 1;
        } else if candidate_limit == 0 {
            break;
        } else {
            upper = candidate_limit - 1;
        }
    }
    if let Some(projected) = best_full {
        return Ok(projected);
    }

    // If the envelope plus non-text structure itself exceeds the budget, use
    // a smaller content-only projection as a last resort.
    let mut lower = 0;
    let mut upper = text_limit;
    let mut best_fit = None;
    while lower <= upper {
        let content_limit = lower + (upper - lower) / 2;
        let fallback = fallback_projection(message, content_limit);
        if serialized_len(&fallback)? <= max_bytes {
            best_fit = Some(fallback);
            lower = content_limit + 1;
        } else if content_limit == 0 {
            break;
        } else {
            upper = content_limit - 1;
        }
    }
    best_fit.ok_or_else(|| "inspection byte limit cannot fit message metadata".to_string())
}

fn full_projection(message: &Message, text_limit: usize) -> ChildInspectionMessage {
    let mut report = TruncationReport::default();
    let mut remaining_nodes = 8;
    let projected = Message {
        id: message.id,
        session_id: message.session_id,
        role: message.role,
        content: report.text(&message.content, bounded_text(&message.content, text_limit)),
        tool_calls: message
            .tool_calls
            .iter()
            .take(2)
            .map(|call| ToolCall {
                id: report.text(&call.id, bounded_text(&call.id, text_limit)),
                name: report.text(&call.name, bounded_text(&call.name, text_limit)),
                arguments: bounded_json_value(
                    &call.arguments,
                    &mut remaining_nodes,
                    text_limit,
                    &mut report,
                ),
            })
            .collect(),
        tool_results: message
            .tool_results
            .iter()
            .take(2)
            .map(|result| ToolResult {
                call_id: report.text(&result.call_id, bounded_text(&result.call_id, text_limit)),
                output: report.text(&result.output, bounded_text(&result.output, text_limit)),
                is_error: result.is_error,
                images: Vec::new(),
            })
            .collect(),
        thinking: message
            .thinking
            .as_deref()
            .map(|thinking| report.text(thinking, bounded_text(thinking, text_limit))),
        token_usage: message.token_usage,
        created_at: message.created_at,
    };
    report.omitted_entries += message.tool_calls.len().saturating_sub(2);
    report.omitted_entries += message.tool_results.len().saturating_sub(2);
    let truncation = report.into_metadata();
    ChildInspectionMessage {
        message: projected,
        truncation,
    }
}

fn fallback_projection(message: &Message, content_limit: usize) -> ChildInspectionMessage {
    let mut report = TruncationReport::default();
    let fallback = Message {
        id: message.id,
        session_id: message.session_id,
        role: message.role,
        content: report.text(
            &message.content,
            bounded_text(&message.content, content_limit),
        ),
        tool_calls: Vec::new(),
        tool_results: Vec::new(),
        thinking: None,
        token_usage: None,
        created_at: message.created_at,
    };
    report.omitted_entries += message.tool_calls.len() + message.tool_results.len();
    report.omitted_fields += usize::from(message.thinking.is_some());
    report.omitted_fields += usize::from(message.token_usage.is_some());
    ChildInspectionMessage {
        message: fallback,
        truncation: report.into_metadata(),
    }
}

fn serialized_len(message: &ChildInspectionMessage) -> Result<usize, String> {
    serde_json::to_vec(message)
        .map(|encoded| encoded.len())
        .map_err(|error| format!("could not encode bounded child message: {error}"))
}

fn bounded_text(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        let keep = max_chars.saturating_sub(TEXT_TRUNCATION_MARKER.chars().count());
        format!(
            "{}{TEXT_TRUNCATION_MARKER}",
            text.chars().take(keep).collect::<String>()
        )
    } else {
        prefix
    }
}

fn bounded_json_value(
    value: &Value,
    remaining_nodes: &mut usize,
    string_limit: usize,
    report: &mut TruncationReport,
) -> Value {
    if *remaining_nodes == 0 {
        report.omitted_fields += 1;
        return Value::String("[truncated]".to_string());
    }
    *remaining_nodes -= 1;
    match value {
        Value::String(text) => Value::String(report.text(text, bounded_text(text, string_limit))),
        Value::Array(items) => {
            let take = items.len().min(4);
            let mut projected = Vec::new();
            for item in items.iter().take(take) {
                if *remaining_nodes == 0 {
                    break;
                }
                projected.push(bounded_json_value(
                    item,
                    remaining_nodes,
                    string_limit,
                    report,
                ));
            }
            report.omitted_entries += items.len().saturating_sub(projected.len());
            if projected.len() < items.len() {
                projected.push(Value::String("[truncated]".to_string()));
            }
            Value::Array(projected)
        }
        Value::Object(fields) => {
            let mut projected = serde_json::Map::new();
            let mut visited = 0;
            for (key, field) in fields.iter().take(4) {
                if *remaining_nodes == 0 {
                    break;
                }
                visited += 1;
                let bounded_key = bounded_text(key, string_limit);
                if bounded_key != *key {
                    report.omitted_fields += 1;
                    let visible_key_chars = bounded_key
                        .strip_suffix(TEXT_TRUNCATION_MARKER)
                        .map_or_else(
                            || bounded_key.chars().count(),
                            |prefix| prefix.chars().count(),
                        );
                    report.omitted_text_chars += key.chars().count() - visible_key_chars;
                }
                if projected
                    .insert(
                        bounded_key,
                        bounded_json_value(field, remaining_nodes, string_limit, report),
                    )
                    .is_some()
                {
                    report.omitted_fields += 1;
                }
            }
            let omitted = fields.len().saturating_sub(visited);
            report.omitted_fields += omitted;
            if omitted > 0
                && projected
                    .insert("__truncated".to_string(), Value::Bool(true))
                    .is_some()
            {
                report.omitted_fields += 1;
            }
            Value::Object(projected)
        }
        Value::Null => Value::Null,
        Value::Bool(value) => Value::Bool(*value),
        Value::Number(value) => Value::Number(value.clone()),
    }
}
