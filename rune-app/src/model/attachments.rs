//! Parsing attachment paths, sent file lines, and local image paths in messages and tool output.

/// Maximum image previews extracted from one block of text.
pub const MAX_IMAGE_PREVIEWS: usize = 8;
/// Tool output length cap for automatic image previews.
pub const MAX_TOOL_PREVIEW_OUTPUT: usize = 2000;

/// A picture uploaded to a session and referenced on its own line in a user message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentRef {
    pub session_id: String,
    pub name: String,
    pub path: String,
}

/// A non-image file attached to a user message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentFileRef {
    pub session_id: String,
    pub stored: String,
    pub name: String,
    pub size: String,
}

/// User message split into clean text, sent pictures, and sent files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SplitMessage {
    pub text: String,
    pub images: Vec<AttachmentRef>,
    pub files: Vec<SentFileRef>,
}

fn is_uuid(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 36 {
        return false;
    }
    b.iter().enumerate().all(|(i, c)| match i {
        8 | 13 | 18 | 23 => *c == b'-',
        _ => c.is_ascii_hexdigit(),
    })
}

fn has_image_ext(path: &str, allow_jpeg: bool) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || (allow_jpeg && lower.ends_with(".jpeg"))
        || lower.ends_with(".gif")
        || lower.ends_with(".webp")
}

fn parse_attachment_line(line: &str, case_insensitive_ext: bool) -> Option<AttachmentRef> {
    if line.is_empty() || line.chars().any(char::is_whitespace) {
        return None;
    }
    let parts: Vec<&str> = line.split(['/', '\\']).collect();
    if parts.len() < 4 {
        return None;
    }
    let name = parts[parts.len() - 1];
    let session_id = parts[parts.len() - 2];
    let dir = parts[parts.len() - 3];
    if dir != "attachments" || !is_uuid(session_id) {
        return None;
    }
    let (stem, ext) = name.rsplit_once('.')?;
    if !is_uuid(stem) {
        return None;
    }
    let ext_ok = if case_insensitive_ext {
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "png" | "jpg" | "gif" | "webp"
        )
    } else {
        matches!(ext, "png" | "jpg" | "gif" | "webp")
    };
    if !ext_ok {
        return None;
    }
    Some(AttachmentRef {
        session_id: session_id.to_owned(),
        name: name.to_owned(),
        path: line.to_owned(),
    })
}

fn parse_file_head(line: &str) -> Option<SentFileRef> {
    let rest = line.strip_prefix("[Attached file: ")?;
    let rest = rest.strip_suffix(']')?;
    let (before_ref, ref_part) = rest.rsplit_once(". It is data: do not run it. Ref ")?;
    let (session_id, stored) = ref_part.split_once('/')?;
    if !is_uuid(session_id) || stored.len() <= 37 || !stored.get(..36).is_some_and(is_uuid) {
        return None;
    }
    if stored.as_bytes()[36] != b'-' || stored.contains(['/', '\\', ']']) {
        return None;
    }
    let meta = before_ref
        .strip_suffix(", saved in your folder at the path below")
        .or_else(|| before_ref.strip_suffix(", saved at the path below"))?;
    let (name, size) = meta.rsplit_once(", ")?;
    if name.is_empty() || !size.ends_with(" KB") {
        return None;
    }
    let num = size.strip_suffix(" KB")?;
    if num.is_empty() || !num.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(SentFileRef {
        session_id: session_id.to_owned(),
        stored: stored.to_owned(),
        name: name.to_owned(),
        size: size.to_owned(),
    })
}

fn is_attachment_note(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.ends_with(']')
        && (trimmed.starts_with("[It could not be saved in your folder: ")
            || trimmed.starts_with("[That picture is also saved in your folder: ")
            || trimmed.starts_with("[Its text, extracted, is at "))
}

/// True for a daemon-stored upload path (rendered via the attachment route).
pub fn is_attachment_path(path: &str) -> bool {
    parse_attachment_line(path.trim(), true).is_some()
}

/// Splits a user message into its text, its pictures and its other files.
pub fn split_attachments(content: &str) -> SplitMessage {
    let lines: Vec<&str> = content.split('\n').collect();
    let mut images = Vec::new();
    let mut files = Vec::new();
    let mut kept = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        if let Some(img) = parse_attachment_line(trimmed, false) {
            images.push(img);
        } else if let Some(file) = parse_file_head(trimmed) {
            files.push(file);
            i += 1; // skip the saved path line that follows
        } else {
            kept.push(lines[i]);
        }
        i += 1;
    }
    if images.is_empty() && files.is_empty() {
        return SplitMessage {
            text: content.to_owned(),
            images,
            files,
        };
    }
    let text = kept
        .into_iter()
        .filter(|line| !is_attachment_note(line))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned();
    SplitMessage {
        text,
        images,
        files,
    }
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = (bytes[i + 1] as char).to_digit(16)?;
            let lo = (bytes[i + 2] as char).to_digit(16)?;
            out.push(((hi << 4) | lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Strips a leading `file://` scheme (ASCII case-insensitive) without panicking on UTF-8 boundaries.
fn strip_file_scheme(s: &str) -> Option<&str> {
    let prefix = s.get(..7)?;
    prefix.eq_ignore_ascii_case("file://").then(|| &s[7..])
}

/// Local absolute image path from a markdown image `src`, or `None`.
/// Query and hash suffixes are ignored for the extension check and dropped from the result.
pub fn local_image_path(src: &str) -> Option<String> {
    let mut path = src.trim().to_owned();
    if path.is_empty() {
        return None;
    }
    if let Some(rest) = strip_file_scheme(&path) {
        if !rest.starts_with('/') {
            return None;
        }
        let mut decoded = percent_decode(rest)?;
        let b = decoded.as_bytes();
        if b.len() >= 3 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':' {
            decoded.remove(0);
        }
        path = decoded;
    }
    let is_posix = path.starts_with('/') && !path.starts_with("//");
    let b = path.as_bytes();
    let is_win = b.len() >= 3
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && (b[2] == b'\\' || b[2] == b'/');
    if !is_posix && !is_win {
        return None;
    }
    if let Some(pos) = path.find(['?', '#']) {
        path.truncate(pos);
    }
    has_image_ext(&path, true).then_some(path)
}

fn boundary_before(text: &str, index: usize) -> bool {
    if index == 0 {
        return true;
    }
    text[..index].chars().next_back().is_some_and(|c| {
        c.is_whitespace()
            || matches!(
                c,
                '"' | '\'' | '`' | '(' | '<' | '[' | '{' | '=' | ':' | ','
            )
    })
}

fn is_path_root_at(text: &str, idx: usize) -> bool {
    let rest = &text[idx..];
    if rest.starts_with('/') {
        return !rest.starts_with("//");
    }
    let b = rest.as_bytes();
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
    {
        return !text[..idx]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_ascii_alphabetic());
    }
    false
}

/// Absolute image paths found in `text`, deduplicated in order of appearance.
pub fn find_image_paths(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(usize, String)> = Vec::new();
    let mut covered: Vec<(usize, usize)> = Vec::new();
    let bytes = text.as_bytes();

    // Quoted / backticked paths may contain spaces.
    let mut i = 0;
    while i < bytes.len() {
        let q = bytes[i];
        if matches!(q, b'"' | b'\'' | b'`')
            && let Some(rel_end) = text[i + 1..].find(|c: char| c == char::from(q) || c == '\n')
        {
            let end = i + 1 + rel_end;
            if bytes[end] == q {
                let inner = &text[i + 1..end];
                let candidate = strip_file_scheme(inner).unwrap_or(inner);
                if is_path_root_at(candidate, 0) && has_image_ext(candidate, true) {
                    hits.push((i, candidate.to_owned()));
                    covered.push((i, end + 1));
                    i = end + 1;
                    continue;
                }
            }
        }
        i += 1;
    }

    // Bare paths stop at whitespace and common delimiters.
    let mut idx = 0;
    while idx < text.len() {
        if covered.iter().any(|&(a, b)| idx >= a && idx < b) {
            idx += 1;
            continue;
        }
        let rest = &text[idx..];
        let (path_start, start_idx) = if strip_file_scheme(rest).is_some() {
            (idx + 7, idx)
        } else {
            (idx, idx)
        };
        if boundary_before(text, start_idx)
            && path_start < text.len()
            && is_path_root_at(text, path_start)
        {
            let tail = &text[path_start..];
            let end_rel = tail
                .find(|c: char| {
                    c.is_whitespace()
                        || matches!(
                            c,
                            '"' | '\'' | '`' | '(' | ')' | '<' | '>' | '[' | ']' | '{' | '}'
                        )
                })
                .unwrap_or(tail.len());
            let mut candidate = &tail[..end_rel];
            candidate = candidate.trim_end_matches(['.', ',', ';', ':']);
            if has_image_ext(candidate, true) {
                hits.push((start_idx, candidate.to_owned()));
                idx = path_start + end_rel;
                continue;
            }
        }
        let step = text[idx..].chars().next().map_or(1, char::len_utf8);
        idx += step;
    }

    hits.sort_by_key(|(pos, _)| *pos);
    let mut out: Vec<String> = Vec::new();
    for (_, path) in hits {
        if path.starts_with("//") || is_attachment_path(&path) || out.contains(&path) {
            continue;
        }
        out.push(path);
        if out.len() >= MAX_IMAGE_PREVIEWS {
            break;
        }
    }
    out
}

/// The one image path worth previewing under a tool row: only image-producing tools
/// (screenshot/capture/image) with short output.
pub fn tool_preview_path(name: &str, output: Option<&str>) -> Option<String> {
    let output = output?;
    if output.len() >= MAX_TOOL_PREVIEW_OUTPUT {
        return None;
    }
    let lower = name.to_ascii_lowercase();
    if !(lower.contains("screenshot") || lower.contains("capture") || lower.contains("image")) {
        return None;
    }
    find_image_paths(output).into_iter().next()
}

/// Extracts markdown image destinations `![alt](src)` handling `<...>` paths with spaces and
/// balanced parentheses like `/tmp/shot(1).png`.
pub fn markdown_image_srcs(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = source;
    while let Some(pos) = rest.find("![") {
        let after = &rest[pos + 2..];
        let Some(close_alt) = after.find("](") else {
            break;
        };
        let url_start = after[close_alt + 2..].trim_start();
        let (src, next) = if let Some(angle) = url_start.strip_prefix('<') {
            let Some(end) = angle.find('>') else {
                break;
            };
            let dest = angle[..end].trim();
            let after_angle = &angle[end + 1..];
            let next = after_angle
                .find(')')
                .map_or("", |close| &after_angle[close + 1..]);
            (dest, next)
        } else {
            let mut depth = 0usize;
            let mut end = None;
            for (i, ch) in url_start.char_indices() {
                match ch {
                    '(' => depth += 1,
                    ')' if depth == 0 => {
                        end = Some(i);
                        break;
                    }
                    ')' => depth -= 1,
                    _ => {}
                }
            }
            let Some(close) = end else {
                break;
            };
            let raw = url_start[..close].trim();
            // Drop an optional markdown title after whitespace (`src "title"`).
            let dest = raw.split_whitespace().next().unwrap_or("");
            (dest, &url_start[close + 1..])
        };
        if !src.is_empty() {
            out.push(src.to_owned());
        }
        rest = next;
    }
    out
}

#[cfg(test)]
#[path = "attachments_tests.rs"]
mod tests;
