//! Which tool-result images are worth resending to the model.
//!
//! Screenshots are large (a 1280×800 PNG is ~1–2k tokens). A browser agent
//! takes many of them, but only the latest few describe the current page, so
//! every provider forwards images from the newest [`MAX_HISTORY_IMAGES`]
//! image-bearing tool results and sends older ones as text only.
//!
//! Models without image input get no image bytes at all: every tool result
//! that carried images gets [`omitted_images_note`] appended instead.

use std::borrow::Cow;
use std::collections::HashSet;

use mahcode_core::model::{Message, Role};

/// How many image-bearing tool results keep their images in a request.
pub const MAX_HISTORY_IMAGES: usize = 3;

/// Indices into `messages` of the tool messages whose images are sent.
pub fn image_message_indices(messages: &[Message]) -> HashSet<usize> {
    messages
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, m)| m.role == Role::Tool && m.tool_results.iter().any(|r| !r.images.is_empty()))
        .take(MAX_HISTORY_IMAGES)
        .map(|(index, _)| index)
        .collect()
}

/// Text that replaces `count` tool-result images for a model without image input.
pub fn omitted_images_note(count: usize, model: &str) -> String {
    format!(
        "[{count} image(s) omitted: model {model} has no image input. Rely on the text of this result; inspect a web page with browser_read_page / browser_find / browser_get_page_text.]"
    )
}

/// Messages to serialize for a request: unchanged for vision models, and with
/// every tool-result image replaced by [`omitted_images_note`] otherwise.
pub fn request_messages(request: &crate::CompletionRequest) -> Cow<'_, [Message]> {
    if request.supports_images {
        Cow::Borrowed(&request.messages)
    } else {
        Cow::Owned(text_only_messages(&request.messages, &request.model))
    }
}

/// Strip all tool-result images, appending the omission note to each result
/// that had any and once to the owning tool message's text.
pub fn text_only_messages(messages: &[Message], model: &str) -> Vec<Message> {
    messages
        .iter()
        .map(|message| {
            let mut message = message.clone();
            let mut total = 0;
            for result in &mut message.tool_results {
                let count = std::mem::take(&mut result.images).len();
                if count > 0 {
                    total += count;
                    append_line(&mut result.output, &omitted_images_note(count, model));
                }
            }
            if total > 0 {
                append_line(&mut message.content, &omitted_images_note(total, model));
            }
            message
        })
        .collect()
}

fn append_line(text: &mut String, note: &str) {
    if !text.is_empty() {
        text.push('\n');
    }
    text.push_str(note);
}
