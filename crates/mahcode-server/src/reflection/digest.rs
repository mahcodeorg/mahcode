//! Session transcript digest builder and secret redaction for reflection.

use mahcode_core::{Role, SessionId};

use crate::db::{Database, ToolCallRecord};
use crate::db_utility::Section;
use crate::error::ServerError;

/// Default character budget for a session digest passed to extraction.
pub const DEFAULT_DIGEST_MAX_CHARS: usize = 40_000;
const ASSISTANT_MAX_CHARS: usize = 600;
const TOOL_ARGS_MAX_CHARS: usize = 120;

/// Compact, secret-redacted representation of a session for memory extraction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionDigest {
    pub session_id: SessionId,
    pub project_id: String,
    pub project_path: String,
    pub project_name: String,
    pub title: Option<String>,
    pub text: String,
    pub user_message_count: usize,
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    match s.char_indices().nth(max_chars) {
        Some((idx, _)) => format!("{}...", &s[..idx]),
        None => s.to_string(),
    }
}

fn is_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'+' | b'/' | b'=')
}

fn scan_token_end(bytes: &[u8], start: usize) -> usize {
    let mut end = start;
    while end < bytes.len() && is_token_char(bytes[end]) {
        end += 1;
    }
    end
}

fn redact_private_keys(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(begin) = rest.find("-----BEGIN ") {
        let after_begin = &rest[begin..];
        if let Some(hdr_end) = after_begin.find("PRIVATE KEY-----") {
            let body_start = begin + hdr_end + "PRIVATE KEY-----".len();
            if let Some(end_rel) = rest[body_start..].find("-----END ")
                && let Some(tail_rel) = rest[body_start + end_rel..].find("-----")
            {
                let after_end_kw = body_start + end_rel + tail_rel + 5;
                out.push_str(&rest[..begin]);
                out.push_str("[REDACTED_PRIVATE_KEY]");
                rest = &rest[after_end_kw..];
                continue;
            }
        }
        out.push_str(&rest[..begin + 11]);
        rest = &rest[begin + 11..];
    }
    out.push_str(rest);
    out
}

fn redact_keyword_tokens(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let bytes = input.as_bytes();
    let lbytes = lower.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        let matched_kw = ["password", "secret", "token", "key"]
            .iter()
            .find(|kw| lbytes[i..].starts_with(kw.as_bytes()));
        if let Some(kw) = matched_kw {
            let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
            let kw_end = i + kw.len();
            let next_ok = kw_end == bytes.len() || !bytes[kw_end].is_ascii_alphanumeric();
            if prev_ok && next_ok {
                out.push_str(&input[i..kw_end]);
                let mut j = kw_end;
                while j < bytes.len()
                    && matches!(bytes[j], b' ' | b'\t' | b'=' | b':' | b'"' | b'\'')
                {
                    out.push(bytes[j] as char);
                    j += 1;
                }
                let tok_end = scan_token_end(bytes, j);
                if tok_end.saturating_sub(j) >= 32 {
                    out.push_str("[REDACTED]");
                    i = tok_end;
                    continue;
                }
                i = j;
                continue;
            }
        }
        let ch = input[i..].chars().next().expect("valid utf8 boundary");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn match_prefixed_secret(bytes: &[u8], i: usize) -> Option<usize> {
    let rest = &bytes[i..];
    let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
    if !prev_ok {
        return None;
    }
    if rest.starts_with(b"sk-")
        || rest.starts_with(b"ghp_")
        || rest.starts_with(b"gho_")
        || rest.starts_with(b"ghu_")
        || rest.starts_with(b"ghs_")
    {
        let end = scan_token_end(bytes, i);
        return (end - i >= 16).then_some(end);
    }
    if rest.len() >= 5
        && rest.starts_with(b"xox")
        && matches!(rest[3], b'b' | b'a' | b'p' | b'r' | b's')
        && rest[4] == b'-'
    {
        let end = scan_token_end(bytes, i);
        return (end - i >= 15).then_some(end);
    }
    if rest.starts_with(b"AKIA") {
        let end = scan_token_end(bytes, i);
        return (end - i >= 20).then_some(end);
    }
    None
}

/// Redact common API keys, Bearer tokens, secret assignments, and private key blocks.
pub fn redact_secrets(input: &str) -> String {
    let stage1 = redact_private_keys(input);
    let stage2 = redact_keyword_tokens(&stage1);
    let bytes = stage2.as_bytes();
    let lower = stage2.to_ascii_lowercase();
    let lbytes = lower.as_bytes();
    let mut out = String::with_capacity(stage2.len());
    let mut i = 0;

    while i < bytes.len() {
        if lbytes[i..].starts_with(b"bearer ")
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            out.push_str(&stage2[i..i + 7]);
            let tok_start = i + 7;
            let tok_end = scan_token_end(bytes, tok_start);
            if tok_end > tok_start {
                out.push_str("[REDACTED]");
                i = tok_end;
                continue;
            }
        }
        if let Some(end) = match_prefixed_secret(bytes, i) {
            out.push_str("[REDACTED]");
            i = end;
            continue;
        }
        let ch = stage2[i..].chars().next().expect("valid utf8 boundary");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub(crate) fn format_tool_call(tc: &ToolCallRecord) -> String {
    let raw_args = tc.arguments.to_string().replace(['\n', '\r'], " ");
    let preview = truncate_chars(raw_args.trim(), TOOL_ARGS_MAX_CHARS);
    if tc.is_error {
        format!("tool:{} {} [error]", tc.tool_name, preview)
    } else {
        format!("tool:{} {}", tc.tool_name, preview)
    }
}

/// Build a compact, secret-redacted digest of a session's messages and tool calls.
pub fn build_session_digest(
    db: &Database,
    session_id: SessionId,
    max_chars: usize,
) -> Result<SessionDigest, ServerError> {
    let session = db
        .get_session(&session_id)?
        .ok_or_else(|| ServerError::NotFoundSession(session_id.to_string()))?;
    let project = db
        .get_project_by_id(&session.project_id)?
        .ok_or_else(|| ServerError::NotFoundProject(session.project_id.clone()))?;
    let messages = db.list_messages(&session_id)?;
    let senders = crate::automated_messages::senders(db, session_id);
    // What a Private chat sent here stays out: the reflection model is General.
    let origins = db.list_message_origins_for_session(session_id)?;
    let from_private: std::collections::HashSet<_> = origins
        .into_iter()
        .filter(|(_, sender)| db.sessions_section(&[*sender]) == Section::Private)
        .map(|(message, _)| message)
        .collect();

    let mut header = format!("Project: {} ({})", project.name, project.path);
    if let Some(title) = session.title.as_deref().filter(|t| !t.trim().is_empty()) {
        header.push_str(&format!("\nSession Title: {title}"));
    }

    let mut entries: Vec<(bool, String)> = Vec::new();
    let mut user_message_count = 0usize;
    for msg in &messages {
        if from_private.contains(&msg.id) {
            continue;
        }
        match msg.role {
            Role::System | Role::Tool => continue,
            Role::User => {
                user_message_count += 1;
                let content = senders.mark(msg.role, msg.id, msg.content.trim());
                entries.push((true, format!("USER: {content}")));
            }
            Role::Assistant => {
                let mut block = String::new();
                let trimmed = msg.content.trim();
                if !trimmed.is_empty() {
                    block.push_str(&format!(
                        "ASSISTANT: {}",
                        truncate_chars(trimmed, ASSISTANT_MAX_CHARS)
                    ));
                }
                for tc in &msg.tool_calls {
                    if !block.is_empty() {
                        block.push('\n');
                    }
                    block.push_str(&format_tool_call(tc));
                }
                if !block.is_empty() {
                    entries.push((false, block));
                }
            }
        }
    }

    let joined = if entries.is_empty() {
        header
    } else {
        let body = entries
            .iter()
            .map(|(_, s)| s.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");
        let full = format!("{header}\n\n{body}");
        if full.chars().count() <= max_chars {
            full
        } else {
            fit_budget(&header, &entries, max_chars)
        }
    };

    Ok(SessionDigest {
        session_id,
        project_id: project.id,
        project_path: project.path,
        project_name: project.name,
        title: session.title,
        text: redact_secrets(&joined),
        user_message_count,
    })
}

fn fit_budget(header: &str, entries: &[(bool, String)], max_chars: usize) -> String {
    let first_user_idx = entries.iter().position(|(is_user, _)| *is_user);
    let mut prefix = header.to_string();
    if let Some(idx) = first_user_idx {
        prefix.push_str("\n\n");
        prefix.push_str(&entries[idx].1);
    }
    let marker = "\n\n... [earlier messages omitted] ...\n\n";
    let prefix_len = prefix.chars().count();
    let marker_len = marker.chars().count();
    if prefix_len + marker_len >= max_chars {
        return truncate_chars(&prefix, max_chars);
    }

    let tail_budget = max_chars - prefix_len - marker_len;
    let start_after = first_user_idx.map_or(0, |i| i + 1);
    let mut tail_rev: Vec<&str> = Vec::new();
    let mut used = 0usize;
    for (_, entry) in entries[start_after..].iter().rev() {
        let cost = entry.chars().count() + 2;
        if used + cost > tail_budget {
            break;
        }
        used += cost;
        tail_rev.push(entry.as_str());
    }
    if tail_rev.is_empty() {
        return truncate_chars(&prefix, max_chars);
    }
    tail_rev.reverse();
    format!("{prefix}{marker}{}", tail_rev.join("\n\n"))
}
