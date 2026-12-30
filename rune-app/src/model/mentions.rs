//! `@` mention parsing, ranking, insertion, and daemon catalog/file lookups,
//! mirroring `frontend/src/lib/mentions.ts` and `frontend/src/api/files.ts`.
//! Offsets are UTF-8 byte indices, matching `rune::TextEdit::anchor` / `focus`.

use serde::Deserialize;

use super::source::Source;

/// Origin of a skill or agent entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CatalogSource {
    Builtin,
    User,
    Project,
    #[serde(other)]
    Other,
}

impl CatalogSource {
    pub fn label(self) -> Option<&'static str> {
        match self {
            Self::Builtin => Some("builtin"),
            Self::User => Some("user"),
            Self::Project => Some("project"),
            Self::Other => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SkillEntry {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_source")]
    pub source: CatalogSource,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct AgentEntry {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_source")]
    pub source: CatalogSource,
}

fn default_source() -> CatalogSource {
    CatalogSource::Other
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileMatchKind {
    File,
    Dir,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct FileMatch {
    pub path: String,
    pub kind: FileMatchKind,
}

/// An `@token` under the caret (UTF-8 byte offsets).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mention {
    /// Byte index of `@`.
    pub start: usize,
    /// Byte index just past the token.
    pub end: usize,
    /// Text after `@` (possibly empty while completing).
    pub query: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MentionKind {
    Skill,
    Agent,
    File,
    Dir,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionItem {
    pub kind: MentionKind,
    pub name: String,
    pub description: String,
    pub source: Option<CatalogSource>,
}

fn is_name_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || ch == '-'
}

fn is_path_char(ch: char) -> bool {
    !ch.is_whitespace() && ch != '@'
}

fn is_word_glue(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '.'
}

fn find_active_mention(
    text: &str,
    cursor: usize,
    is_char: impl Fn(char) -> bool,
) -> Option<Mention> {
    if cursor == 0 || cursor > text.len() || !text.is_char_boundary(cursor) {
        return None;
    }
    let start = text[..cursor].rfind('@')?;
    if let Some(before) = text[..start].chars().next_back()
        && is_word_glue(before)
    {
        return None;
    }
    let mut end = cursor;
    for (rel, ch) in text[cursor..].char_indices() {
        if !is_char(ch) {
            break;
        }
        end = cursor + rel + ch.len_utf8();
    }
    let query = &text[start + 1..end];
    if !query.chars().all(&is_char) {
        return None;
    }
    Some(Mention {
        start,
        end,
        query: query.to_owned(),
    })
}

/// The `@` token containing `cursor`, excluding e-mail addresses and tokens
/// glued to a preceding word or `.` (same rules as `activeMention`).
pub fn active_mention(text: &str, cursor: usize) -> Option<Mention> {
    find_active_mention(text, cursor, is_name_char)
}

/// The `@` path token containing `cursor`, accepting any non-whitespace
/// character except `@` (same e-mail/word-glue exclusion rules as `active_mention`).
pub fn active_path_mention(text: &str, cursor: usize) -> Option<Mention> {
    find_active_mention(text, cursor, is_path_char)
}

fn is_subsequence(query: &str, name: &str) -> bool {
    let mut hay = name.chars();
    for needle_ch in query.chars() {
        if !hay.any(|c| c == needle_ch) {
            return false;
        }
    }
    true
}

/// Prefix, then substring, then subsequence matches; ties by lowercase name then original name.
pub fn filter_mentions(items: &[MentionItem], query: &str) -> Vec<MentionItem> {
    let needle = query.to_lowercase();
    let mut ranked: Vec<(u8, String, &MentionItem)> = Vec::new();
    for item in items {
        let lower = item.name.to_lowercase();
        let rank = if lower.starts_with(&needle) {
            0
        } else if lower.contains(&needle) {
            1
        } else if is_subsequence(&needle, &lower) {
            2
        } else {
            continue;
        };
        ranked.push((rank, lower, item));
    }
    ranked.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.name.cmp(&b.2.name))
    });
    ranked
        .into_iter()
        .map(|(_, _, item)| item.clone())
        .collect()
}

/// Skills first, then agents; each section ranked independently.
pub fn mention_matches(items: &[MentionItem], query: &str) -> Vec<MentionItem> {
    let skills: Vec<MentionItem> = items
        .iter()
        .filter(|item| item.kind == MentionKind::Skill)
        .cloned()
        .collect();
    let agents: Vec<MentionItem> = items
        .iter()
        .filter(|item| item.kind == MentionKind::Agent)
        .cloned()
        .collect();
    let mut out = filter_mentions(&skills, query);
    out.extend(filter_mentions(&agents, query));
    out
}

/// Replaces the token with `@name` (or `@"path with space"` / `@dir/` for files and dirs).
/// Returns `(updated_text, new_cursor_byte)`.
pub fn apply_mention(
    text: &str,
    mention: &Mention,
    kind: MentionKind,
    name: &str,
) -> (String, usize) {
    let before = &text[..mention.start];
    let tail = &text[mention.end..];

    if kind == MentionKind::Dir {
        let dir_path = if name.ends_with('/') {
            name.to_owned()
        } else {
            format!("{name}/")
        };
        let head = format!("{before}@{dir_path}");
        let cursor = head.len();
        return (format!("{head}{tail}"), cursor);
    }

    let formatted = if kind == MentionKind::File && name.chars().any(char::is_whitespace) {
        format!("\"{name}\"")
    } else {
        name.to_owned()
    };
    let head = format!("{before}@{formatted}");
    let cursor = head.len() + 1;
    if tail.starts_with(' ') {
        (format!("{head}{tail}"), cursor)
    } else {
        (format!("{head} {tail}"), cursor)
    }
}

/// Builds the `/api/skills` and `/api/agents` catalog for a session, keeping one list if the other fails.
pub fn merge_catalog(
    skills: Result<Vec<SkillEntry>, String>,
    agents: Result<Vec<AgentEntry>, String>,
) -> Result<Vec<MentionItem>, String> {
    if let (Err(err), Err(_)) = (&skills, &agents) {
        return Err(err.clone());
    }
    let mut items = Vec::new();
    if let Ok(list) = skills {
        for s in list {
            items.push(MentionItem {
                kind: MentionKind::Skill,
                name: s.name,
                description: s.description,
                source: Some(s.source),
            });
        }
    }
    if let Ok(list) = agents {
        for a in list {
            items.push(MentionItem {
                kind: MentionKind::Agent,
                name: a.name,
                description: a.description,
                source: Some(a.source),
            });
        }
    }
    Ok(items)
}

fn encode_query(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

/// Fetches skills and agents for `session_id` from the daemon (or fixtures).
pub fn fetch_mention_catalog(
    source: &Source,
    session_id: &str,
) -> Result<Vec<MentionItem>, String> {
    match source {
        Source::Daemon(client) => {
            let encoded = encode_query(session_id);
            let skills = client
                .get(&format!("/api/skills?session_id={encoded}"))
                .and_then(|(body, _)| {
                    serde_json::from_str::<Vec<SkillEntry>>(&body)
                        .map_err(|e| format!("Bad skills response: {e}"))
                });
            let agents = client
                .get(&format!("/api/agents?session_id={encoded}"))
                .and_then(|(body, _)| {
                    serde_json::from_str::<Vec<AgentEntry>>(&body)
                        .map_err(|e| format!("Bad agents response: {e}"))
                });
            merge_catalog(skills, agents)
        }
        Source::Fixtures(dir) => {
            let skills = read_fixture_list::<SkillEntry>(
                dir,
                &format!("skills_{session_id}.json"),
                "skills.json",
            );
            let agents = read_fixture_list::<AgentEntry>(
                dir,
                &format!("agents_{session_id}.json"),
                "agents.json",
            );
            merge_catalog(skills, agents)
        }
    }
}

fn read_fixture_list<T: serde::de::DeserializeOwned>(
    dir: &std::path::Path,
    specific: &str,
    fallback: &str,
) -> Result<Vec<T>, String> {
    let path = [dir.join(specific), dir.join(fallback)]
        .into_iter()
        .find(|p| p.exists())
        .unwrap_or_else(|| dir.join(fallback));
    match std::fs::read_to_string(&path) {
        Ok(body) => {
            if let Ok(err) = serde_json::from_str::<serde_json::Value>(&body)
                && let Some(msg) = err.get("error").and_then(|v| v.as_str())
            {
                return Err(msg.to_owned());
            }
            serde_json::from_str::<Vec<T>>(&body).map_err(|e| format!("{}: {e}", path.display()))
        }
        Err(_) => Ok(Vec::new()),
    }
}

/// Searches workspace files for `GET /api/workspaces/{id}/files` (or fixtures).
pub fn search_workspace_files(
    source: &Source,
    workspace_id: &str,
    query: &str,
    limit: usize,
) -> Result<Vec<FileMatch>, String> {
    match source {
        Source::Daemon(client) => {
            let ws = encode_query(workspace_id);
            let q = encode_query(query);
            let path = format!("/api/workspaces/{ws}/files?q={q}&limit={limit}");
            let (body, _) = client.get(&path)?;
            serde_json::from_str::<Vec<FileMatch>>(&body)
                .map_err(|e| format!("Bad workspace files response: {e}"))
        }
        Source::Fixtures(dir) => {
            let all = read_fixture_list::<FileMatch>(
                dir,
                &format!("files_{workspace_id}.json"),
                "files.json",
            )?;
            let needle = query.to_lowercase();
            Ok(all
                .into_iter()
                .filter(|f| needle.is_empty() || f.path.to_lowercase().contains(&needle))
                .take(limit)
                .collect())
        }
    }
}
