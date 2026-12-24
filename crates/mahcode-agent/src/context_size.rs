//! How many tokens messages take in a request.
//!
//! Every size is a rough one token per four characters. A tool message keeps
//! its output twice, in `content` and in its result, and a request carries one
//! of them, so it is counted once. Reasoning traces are not counted, since no
//! provider sends them back, and neither are images.

use mahcode_core::{Message, Role};

/// Tokens of one message exactly as given.
pub fn message_tokens(message: &Message) -> usize {
    let repeated = message.role == Role::Tool
        && message
            .tool_results
            .iter()
            .any(|result| result.output == message.content);
    let mut chars = if repeated { 0 } else { message.content.chars().count() };
    for call in &message.tool_calls {
        chars += call.name.chars().count();
        chars += call.arguments.to_string().chars().count();
    }
    for result in &message.tool_results {
        chars += result.output.chars().count();
    }
    chars.div_ceil(4)
}

/// Tokens of a history as a request carries it: with tool output capped and
/// old output omitted, by the same rules that build the request.
pub fn sent_tokens(messages: &[Message]) -> usize {
    let mut sent = messages.to_vec();
    crate::tool_history::bound(&mut sent);
    sent.iter().map(message_tokens).sum()
}

#[cfg(test)]
#[path = "context_size_tests.rs"]
mod tests;
