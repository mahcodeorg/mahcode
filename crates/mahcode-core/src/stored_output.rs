//! Cleaning tool output stored by earlier builds before it goes to a model.
//!
//! `read` used to print images as a base64 `[Data URL: …]` line in its text.
//! A model cannot see such a line, so it only costs context.

use std::borrow::Cow;

/// What replaces a stored image data URL.
pub const REMOVED_IMAGE_DATA_NOTE: &str =
    "[Image data removed from history; read the file again to view it.]";

const OPENING: &str = "[Data URL: data:";
const ENCODING: &str = ";base64,";
/// Longest media type accepted between `data:` and `;base64,`.
const MAX_MEDIA_TYPE_BYTES: usize = 64;

/// Replace every `[Data URL: data:…;base64,…]` line in `text` with
/// [`REMOVED_IMAGE_DATA_NOTE`]. Only the exact shape `read` printed matches:
/// at the start of a line, with a base64 payload.
pub fn strip_image_data_urls(text: &str) -> Cow<'_, str> {
    let mut out = String::new();
    let mut copied = 0;
    for (start, _) in text.match_indices(OPENING) {
        if start < copied || (start > 0 && !text[..start].ends_with('\n')) {
            continue;
        }
        let Some(length) = data_url_length(&text[start..]) else {
            continue;
        };
        out.push_str(&text[copied..start]);
        out.push_str(REMOVED_IMAGE_DATA_NOTE);
        copied = start + length;
    }
    if copied == 0 {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[copied..]);
    Cow::Owned(out)
}

/// Bytes of the data URL line starting `text`, if it is one.
fn data_url_length(text: &str) -> Option<usize> {
    let rest = &text[OPENING.len()..];
    let media_type = rest.find(ENCODING)?;
    if media_type > MAX_MEDIA_TYPE_BYTES || rest[..media_type].contains(char::is_whitespace) {
        return None;
    }
    let payload = &rest[media_type + ENCODING.len()..];
    let end = payload
        .bytes()
        .position(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=')))
        .unwrap_or(payload.len());
    // A payload cut short has no closing bracket but still ends its line.
    let closing = match payload.as_bytes().get(end) {
        Some(b']') => 1,
        Some(b'\n' | b'\r') | None => 0,
        Some(_) => return None,
    };
    (end > 0).then_some(OPENING.len() + media_type + ENCODING.len() + end + closing)
}

#[cfg(test)]
#[path = "stored_output_tests.rs"]
mod tests;
