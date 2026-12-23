//! Which tool output a request carries.
//!
//! The cut is derived from the history alone by walking it from the start, so
//! it survives turns and restarts without stored state, and appending messages
//! never moves it until the next batch is due. Results are grouped by the step
//! that produced them (a run of tool messages). When the carried output passes
//! [`MAX_TOOL_HISTORY_BYTES`] after a step, the oldest results are omitted
//! down to [`TRIMMED_TOOL_HISTORY_BYTES`]. The step that just ran is only cut
//! when it alone exceeds the upper limit, oldest result first.
//!
//! Every omitted result carries the omission marker. Outputs no longer than
//! the marker are never replaced and do not count towards the limits, which
//! also makes bounding an already bounded history change nothing.

use mahcode_core::{Message, Role};

use crate::context::{
    MAX_TOOL_HISTORY_BYTES, MAX_TOOL_RESULT_BYTES, TOOL_OUTPUT_OMISSION_MARKER,
    TOOL_OUTPUT_TRUNCATION_MARKER, TRIMMED_TOOL_HISTORY_BYTES,
};

/// Cap every tool result, then omit everything before the batch cut.
pub(crate) fn bound(messages: &mut [Message]) {
    // Sizes of all outputs in order; the first `cut` of them are omitted.
    let mut sizes: Vec<usize> = Vec::new();
    let mut cut = 0;
    let mut carried = 0;
    let mut step_start = 0;
    // For each tool message, the result its `content` repeats.
    let mut mirrors: Vec<Option<usize>> = Vec::new();
    for index in 0..messages.len() {
        if messages[index].role != Role::Tool {
            continue;
        }
        let message = &mut messages[index];
        let mirror = message
            .tool_results
            .iter()
            .position(|result| result.output == message.content);
        mirrors.push(mirror);
        for output in outputs(message, mirror) {
            truncate_tool_output(output, MAX_TOOL_RESULT_BYTES);
            sizes.push(counted_size(output));
            carried += counted_size(output);
        }
        if messages
            .get(index + 1)
            .is_some_and(|m| m.role == Role::Tool)
        {
            continue;
        }
        if carried > MAX_TOOL_HISTORY_BYTES {
            while carried > TRIMMED_TOOL_HISTORY_BYTES && cut < step_start {
                carried -= sizes[cut];
                cut += 1;
            }
            while carried > MAX_TOOL_HISTORY_BYTES {
                carried -= sizes[cut];
                cut += 1;
            }
        }
        step_start = sizes.len();
    }

    let tool_messages = messages.iter_mut().filter(|m| m.role == Role::Tool);
    for (message, mirror) in tool_messages.zip(mirrors) {
        for output in outputs(message, mirror) {
            if cut == 0 {
                break;
            }
            cut -= 1;
            if counted_size(output) > 0 {
                *output = TOOL_OUTPUT_OMISSION_MARKER.to_string();
            }
        }
        // Keep the duplicate representation in sync for providers that read
        // `content` rather than `tool_results`.
        if let Some(mirror) = mirror {
            message.content = message.tool_results[mirror].output.clone();
        }
    }
}

/// The distinct outputs of one tool message: its results, then its `content`
/// when that is not a copy of one of them.
fn outputs(message: &mut Message, mirror: Option<usize>) -> impl Iterator<Item = &mut String> {
    let own_content = mirror.is_none().then_some(&mut message.content);
    message
        .tool_results
        .iter_mut()
        .map(|result| &mut result.output)
        .chain(own_content)
}

fn counted_size(output: &str) -> usize {
    if output.len() > TOOL_OUTPUT_OMISSION_MARKER.len() {
        output.len()
    } else {
        0
    }
}

/// Truncate an output at a UTF-8 boundary, keeping the explanatory marker
/// within the byte budget.
fn truncate_tool_output(value: &mut String, max_bytes: usize) {
    if value.len() <= max_bytes {
        return;
    }
    let mut end = max_bytes - TOOL_OUTPUT_TRUNCATION_MARKER.len();
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    value.truncate(end);
    value.push_str(TOOL_OUTPUT_TRUNCATION_MARKER);
}

#[cfg(test)]
#[path = "tool_history_tests.rs"]
mod tests;
