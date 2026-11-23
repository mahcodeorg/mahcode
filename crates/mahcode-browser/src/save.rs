//! `save_to` for `browser_computer` screenshots: write the captured image to
//! a file so it can be shown to the user or attached to a report.
//!
//! The path goes through the same workspace guard as the `write` tool:
//! inside the workspace it is written directly, outside it pauses for the
//! user's permission.

use base64::Engine;
use mahcode_core::ToolResult;
use mahcode_core::tool::{PermissionCapability, ToolContext, ToolError};
use mahcode_tools::path::resolve_path_with_permission;
use serde_json::Value;

/// Parameter name on `browser_computer`.
pub const SAVE_TO: &str = "save_to";

/// Remove `save_to` from `params` (the extension does not know it) and
/// return its value when it is a non-empty string.
pub fn take_save_to(params: &mut Value) -> Option<String> {
    let value = params.as_object_mut()?.remove(SAVE_TO)?;
    value.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

/// File extension for an image media type.
pub fn extension_for(media_type: &str) -> &'static str {
    match media_type {
        "image/jpeg" | "image/jpg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        _ => "png",
    }
}

/// `path` with the extension matching `media_type` when it has none.
pub fn with_extension(path: &str, media_type: &str) -> String {
    if std::path::Path::new(path).extension().is_some() {
        path.to_owned()
    } else {
        format!("{path}.{}", extension_for(media_type))
    }
}

/// Write the first image of `result` to `path` and note it in the output.
/// A missing image, a denied path or a failed write becomes a line in the
/// output; the screenshot itself still reaches the model. Only cancellation
/// is returned as an error.
pub async fn save_first_image(
    ctx: &ToolContext,
    call_id: &str,
    tool_name: &str,
    arguments: Value,
    path: &str,
    result: &mut ToolResult,
) -> Result<(), ToolError> {
    let Some(image) = result.images.first() else {
        push_line(result, format!("{SAVE_TO}: no image in this result, nothing saved."));
        return Ok(());
    };
    let path = with_extension(path, &image.media_type);
    let bytes = match base64::engine::general_purpose::STANDARD.decode(image.data.as_bytes()) {
        Ok(bytes) => bytes,
        Err(error) => {
            push_line(result, format!("{SAVE_TO}: screenshot data is not valid base64: {error}"));
            return Ok(());
        }
    };
    let resolved =
        match resolve_path_with_permission(ctx, call_id, tool_name, arguments, &path, PermissionCapability::Write)
            .await
        {
            Ok(resolved) => resolved,
            Err(ToolError::Cancelled) => return Err(ToolError::Cancelled),
            Err(error) => {
                push_line(result, format!("{SAVE_TO}: not saved to {path}: {error}"));
                return Ok(());
            }
        };
    if let Some(parent) = resolved.parent()
        && let Err(error) = tokio::fs::create_dir_all(parent).await
    {
        push_line(result, format!("{SAVE_TO}: cannot create {}: {error}", parent.display()));
        return Ok(());
    }
    match tokio::fs::write(&resolved, &bytes).await {
        Ok(()) => push_line(result, format!("Saved screenshot to {} ({} bytes).", resolved.display(), bytes.len())),
        Err(error) => push_line(result, format!("{SAVE_TO}: cannot write {}: {error}", resolved.display())),
    }
    Ok(())
}

fn push_line(result: &mut ToolResult, line: String) {
    if !result.output.is_empty() {
        result.output.push('\n');
    }
    result.output.push_str(&line);
}
