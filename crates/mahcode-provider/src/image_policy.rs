//! Which tool-result images are worth resending to the model.
//!
//! Screenshots are large (a 1280×800 PNG is ~1–2k tokens). A browser agent
//! takes many of them, but only the latest few describe the current page, so
//! every provider forwards images from the newest [`MAX_HISTORY_IMAGES`]
//! image-bearing tool results and sends older ones as text only.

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
