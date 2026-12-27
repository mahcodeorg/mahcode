//! Shared helpers for splitting YAML frontmatter fences with LF or CRLF endings.

/// Strips a leading `---\n` or `---\r\n` opening fence from `content`.
pub(crate) fn strip_opening_fence(content: &str) -> Option<&str> {
    content
        .strip_prefix("---\n")
        .or_else(|| content.strip_prefix("---\r\n"))
}

/// Finds the first closing `---` fence on its own line (`\n---` followed by
/// `\n` or `\r\n`) within `rest` (the text after the opening fence), returning
/// `(frontmatter, body)` with any trailing `\r` trimmed from `frontmatter`.
pub(crate) fn split_closing_fence(rest: &str) -> Option<(&str, &str)> {
    let mut offset = 0;
    while let Some(rel) = rest[offset..].find("\n---") {
        let pos = offset + rel;
        let after = &rest[pos + 4..];
        if let Some(body) = after
            .strip_prefix('\n')
            .or_else(|| after.strip_prefix("\r\n"))
        {
            let frontmatter = rest[..pos].strip_suffix('\r').unwrap_or(&rest[..pos]);
            return Some((frontmatter, body));
        }
        offset = pos + 4;
    }
    None
}
