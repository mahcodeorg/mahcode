//! Bot Context types, text helpers, HTTP client calls, and stamped per-open worker protocol.
//!
//! Mirrors `frontend/src/api/botContext.ts` and
//! `frontend/src/components/session/overview/context/contextText.ts`.

use std::sync::mpsc::Receiver;
use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::api::Client;
use super::compaction::{CompactionLiveResponse, CompactionLiveSnapshot, ModelRetry};
use super::source::Source;

fn nullable<'de, D, T>(de: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(de)?.unwrap_or_default())
}

pub const CONTEXT_SECTIONS: &[&str] = &[
    "focus",
    "active_work",
    "decisions",
    "preferences",
    "open_questions",
    "key_facts",
];

pub const HISTORY_PAGE: usize = 20;
pub const UNDO_CONFLICT: &str = "This item has changed since then, so the change can no longer be undone. Edit the item directly instead.";

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct BotContextItem {
    pub id: String,
    #[serde(deserialize_with = "nullable")]
    pub section: String,
    #[serde(deserialize_with = "nullable")]
    pub text: String,
    #[serde(deserialize_with = "nullable")]
    pub status: String,
    #[serde(deserialize_with = "nullable")]
    pub pinned: bool,
    #[serde(deserialize_with = "nullable")]
    pub edited_by: String,
    pub source_message_id: Option<String>,
    pub source_quote: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub created_at: i64,
    #[serde(deserialize_with = "nullable")]
    pub updated_at: i64,
    pub confirmed_at: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct BotContextProgress {
    #[serde(deserialize_with = "nullable")]
    pub stage: String,
    #[serde(deserialize_with = "nullable")]
    pub chunk: u32,
    #[serde(deserialize_with = "nullable")]
    pub chunks: u32,
    pub retry: Option<ModelRetry>,
    #[serde(deserialize_with = "nullable")]
    pub queued: bool,
}

/// `GET /api/bots/{id}/context`; times are epoch milliseconds.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct BotContext {
    #[serde(deserialize_with = "nullable")]
    pub enabled: bool,
    #[serde(deserialize_with = "nullable")]
    pub building: bool,
    #[serde(deserialize_with = "nullable")]
    pub version: u64,
    pub updated_at: Option<i64>,
    pub last_attempt_at: Option<i64>,
    pub last_error: Option<String>,
    pub last_failed_at: Option<i64>,
    pub read_messages: Option<u64>,
    pub total_messages: Option<u64>,
    #[serde(deserialize_with = "nullable")]
    pub updating: bool,
    pub utility_missing: Option<String>,
    pub progress: Option<BotContextProgress>,
    #[serde(deserialize_with = "nullable")]
    pub pending_messages: u64,
    #[serde(deserialize_with = "nullable")]
    pub rendered: String,
    #[serde(deserialize_with = "nullable")]
    pub rendered_chars: u64,
    #[serde(deserialize_with = "nullable")]
    pub budget_chars: u64,
    #[serde(deserialize_with = "nullable")]
    pub items: Vec<BotContextItem>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct BotContextChange {
    pub id: String,
    #[serde(deserialize_with = "nullable")]
    pub item_id: String,
    #[serde(deserialize_with = "nullable")]
    pub action: String,
    #[serde(deserialize_with = "nullable")]
    pub actor: String,
    #[serde(deserialize_with = "nullable")]
    pub trigger: String,
    pub before: Option<BotContextItem>,
    pub after: Option<BotContextItem>,
    pub quote: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub created_at: i64,
    #[serde(deserialize_with = "nullable")]
    pub undone: bool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct BotContextChangePage {
    #[serde(deserialize_with = "nullable")]
    pub changes: Vec<BotContextChange>,
    /// `before` for the next older page; `None` at the end (or absent on older daemons).
    pub next_cursor: Option<String>,
    /// Whether `next_cursor` key was present in the JSON payload (absent means unpaged daemon).
    #[serde(skip)]
    pub paged: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct NewContextItem {
    pub section: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct PatchContextItem {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
}

impl PatchContextItem {
    pub fn is_empty(&self) -> bool {
        self.section.is_none()
            && self.text.is_none()
            && self.status.is_none()
            && self.pinned.is_none()
    }
}

pub fn section_label(section: &str) -> &'static str {
    match section {
        "focus" => "Focus",
        "active_work" => "Active work",
        "decisions" => "Decisions",
        "preferences" => "Preferences",
        "open_questions" => "Open questions",
        "key_facts" => "Key facts",
        _ => "Other",
    }
}

pub fn stage_label(stage: &str) -> &'static str {
    match stage {
        "reading" => "Reading new messages",
        "extracting" => "Extracting facts",
        "verifying" => "Verifying",
        "saving" => "Saving",
        "cleaning" => "Cleaning up",
        _ => "Starting…",
    }
}

pub fn action_label(action: &str) -> &str {
    match action {
        "add" => "Added",
        "update" => "Updated",
        "confirm" => "Confirmed",
        "done" => "Marked done",
        "outdated" => "Marked outdated",
        "archive" => "Archived",
        "delete" => "Deleted",
        "undo" => "Undone",
        other => other,
    }
}

pub fn trigger_label(trigger: &str) -> &str {
    match trigger {
        "compaction" => "compaction",
        "idle" => "background update",
        "limit" => "update before compaction",
        "manual" => "manual update",
        "user" => "hand edit",
        other => other,
    }
}

pub fn status_label(status: &str) -> &str {
    match status {
        "archived" => "Archived",
        "done" => "Done",
        "outdated" => "Outdated",
        other => other,
    }
}

pub fn stage_share(stage: &str) -> f32 {
    match stage {
        "reading" => 0.05,
        "extracting" => 0.30,
        "verifying" => 0.65,
        "saving" => 0.85,
        "cleaning" => 0.92,
        _ => 0.0,
    }
}

pub fn progress_fraction(progress: Option<&BotContextProgress>) -> f32 {
    let Some(p) = progress else {
        return 0.0;
    };
    if p.chunks < 1 {
        return 0.0;
    }
    let done = p.chunk.saturating_sub(1) as f32 + stage_share(&p.stage);
    (done / p.chunks as f32).clamp(0.0, 1.0)
}

pub fn plural(n: u64, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

pub fn history_text(read: Option<u64>, total: Option<u64>) -> Option<String> {
    let (Some(read), Some(total @ 1..)) = (read, total) else {
        return None;
    };
    let pct = read * 100 / total;
    Some(format!(
        "Read {read} of {} ({pct}%)",
        plural(total, "message")
    ))
}

pub fn progress_text(progress: Option<&BotContextProgress>) -> String {
    let Some(p) = progress.filter(|p| !p.stage.is_empty()) else {
        return "Starting…".to_owned();
    };
    let mut out = stage_label(&p.stage).to_owned();
    if p.chunks > 1 {
        out.push_str(&format!(" · part {} of {}", p.chunk, p.chunks));
    }
    if p.queued {
        out.push_str(" · Waiting for a free slot");
    } else if let Some(r) = &p.retry {
        out.push_str(&format!(
            " · Retrying {} of {} in {}s",
            r.attempt, r.max_retries, r.retry_in_seconds
        ));
    }
    out
}

/// HTTP failure preserving status code (e.g. 409 conflict on update/undo).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextError {
    pub status: u16,
    pub message: String,
}

impl ContextError {
    fn offline(message: impl Into<String>) -> Self {
        Self {
            status: 0,
            message: message.into(),
        }
    }
}

fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn parse_error(status: u16, body: &str) -> ContextError {
    let value: Value = serde_json::from_str(body).unwrap_or_default();
    let message = ["message", "error"]
        .iter()
        .find_map(|k| value.get(*k).and_then(Value::as_str))
        .map(str::to_owned)
        .unwrap_or_else(|| format!("The daemon answered {status}"));
    ContextError { status, message }
}

fn call(
    client: &Client,
    method: &str,
    path: &str,
    body: Option<String>,
) -> Result<(u16, String), ContextError> {
    let url = format!("{}{path}", client.base);
    let timeout = Duration::from_secs(30);
    let result = match method {
        "GET" => client
            .agent
            .get(&url)
            .config()
            .http_status_as_error(false)
            .timeout_global(Some(timeout))
            .build()
            .call(),
        "DELETE" => client
            .agent
            .delete(&url)
            .config()
            .http_status_as_error(false)
            .timeout_global(Some(timeout))
            .build()
            .call(),
        "POST" => {
            let req = client
                .agent
                .post(&url)
                .config()
                .http_status_as_error(false)
                .timeout_global(Some(timeout))
                .build();
            match body {
                Some(b) => req.content_type("application/json").send(b),
                None => req.send_empty(),
            }
        }
        "PATCH" => client
            .agent
            .patch(&url)
            .config()
            .http_status_as_error(false)
            .timeout_global(Some(timeout))
            .build()
            .content_type("application/json")
            .send(body.unwrap_or_else(|| "{}".into())),
        _ => return Err(ContextError::offline("unsupported method")),
    };
    let mut response = result.map_err(|e| ContextError::offline(e.to_string()))?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err(parse_error(status, &text));
    }
    Ok((status, text))
}

fn base(bot_id: &str) -> String {
    format!("/api/bots/{}/context", encode(bot_id))
}

pub fn fetch_compaction_live(
    source: &Source,
    session_id: &str,
) -> Result<Option<CompactionLiveSnapshot>, String> {
    match source {
        Source::Daemon(client) => {
            let path = format!("/api/sessions/{}/compaction/live", encode(session_id));
            let body = client.get(&path)?.0;
            let resp: CompactionLiveResponse =
                serde_json::from_str(&body).map_err(|e| format!("unexpected response: {e}"))?;
            Ok(resp.live)
        }
        Source::Fixtures(dir) => {
            let path = dir.join(format!("compaction_live_{session_id}.json"));
            match std::fs::read_to_string(path) {
                Ok(body) => {
                    let resp: CompactionLiveResponse = serde_json::from_str(&body)
                        .map_err(|e| format!("unexpected response: {e}"))?;
                    Ok(resp.live)
                }
                Err(_) => Ok(None),
            }
        }
    }
}

pub fn parse_change_page(body: &str) -> Result<BotContextChangePage, String> {
    let value: Value =
        serde_json::from_str(body).map_err(|e| format!("unexpected response: {e}"))?;
    let paged = value.get("next_cursor").is_some();
    let mut page: BotContextChangePage =
        serde_json::from_value(value).map_err(|e| format!("unexpected response: {e}"))?;
    page.paged = paged;
    Ok(page)
}

#[derive(Clone, Debug)]
pub enum ContextCommand {
    FetchCompactionLive {
        session_id: String,
    },
    FetchContext {
        bot_id: String,
    },
    UpdateContext {
        bot_id: String,
    },
    AddItem {
        bot_id: String,
        item: NewContextItem,
    },
    PatchItem {
        bot_id: String,
        item_id: String,
        patch: PatchContextItem,
    },
    DeleteItem {
        bot_id: String,
        item_id: String,
    },
    ListChanges {
        bot_id: String,
        limit: usize,
        before: Option<String>,
        append: bool,
    },
    UndoChange {
        bot_id: String,
        change_id: String,
    },
}

#[derive(Clone, Debug)]
pub struct StampedContextCommand {
    pub generation: u64,
    pub command: ContextCommand,
}

#[derive(Debug)]
pub enum ContextReply {
    CompactionLive {
        session_id: String,
        result: Result<Option<CompactionLiveSnapshot>, String>,
    },
    ContextFetched {
        bot_id: String,
        result: Result<BotContext, ContextError>,
    },
    UpdateStarted {
        bot_id: String,
        result: Result<(), ContextError>,
    },
    ItemSaved {
        bot_id: String,
        result: Result<BotContextItem, ContextError>,
    },
    ItemPatched {
        bot_id: String,
        result: Result<BotContextItem, ContextError>,
    },
    ItemDeleted {
        bot_id: String,
        result: Result<(), ContextError>,
    },
    ChangesListed {
        bot_id: String,
        append: bool,
        result: Result<BotContextChangePage, ContextError>,
    },
    ChangeUndone {
        bot_id: String,
        change_id: String,
        result: Result<(), ContextError>,
    },
}

#[derive(Debug)]
pub struct StampedContextReply {
    pub generation: u64,
    pub reply: ContextReply,
}

pub fn execute(source: &Source, cmd: ContextCommand) -> ContextReply {
    match cmd {
        ContextCommand::FetchCompactionLive { session_id } => {
            let result = fetch_compaction_live(source, &session_id);
            ContextReply::CompactionLive { session_id, result }
        }
        ContextCommand::FetchContext { bot_id } => {
            let result = match source {
                Source::Daemon(client) => {
                    call(client, "GET", &base(&bot_id), None).and_then(|(_, b)| {
                        serde_json::from_str(&b).map_err(|e| ContextError::offline(e.to_string()))
                    })
                }
                Source::Fixtures(dir) => {
                    match std::fs::read_to_string(dir.join(format!("context_{bot_id}.json"))) {
                        Ok(b) => serde_json::from_str(&b)
                            .map_err(|e| ContextError::offline(e.to_string())),
                        Err(e) => Err(ContextError::offline(e.to_string())),
                    }
                }
            };
            ContextReply::ContextFetched { bot_id, result }
        }
        ContextCommand::UpdateContext { bot_id } => {
            let result = match source {
                Source::Daemon(client) => {
                    call(client, "POST", &format!("{}/update", base(&bot_id)), None).map(|_| ())
                }
                Source::Fixtures(_) => Err(ContextError::offline("Saved responses are read only")),
            };
            ContextReply::UpdateStarted { bot_id, result }
        }
        ContextCommand::AddItem { bot_id, item } => {
            let result = match source {
                Source::Daemon(client) => {
                    let body = serde_json::to_string(&item).unwrap_or_default();
                    call(
                        client,
                        "POST",
                        &format!("{}/items", base(&bot_id)),
                        Some(body),
                    )
                    .and_then(|(_, b)| {
                        serde_json::from_str(&b).map_err(|e| ContextError::offline(e.to_string()))
                    })
                }
                Source::Fixtures(_) => Err(ContextError::offline("Saved responses are read only")),
            };
            ContextReply::ItemSaved { bot_id, result }
        }
        ContextCommand::PatchItem {
            bot_id,
            item_id,
            patch,
        } => {
            let result = match source {
                Source::Daemon(client) => {
                    let body = serde_json::to_string(&patch).unwrap_or_default();
                    call(
                        client,
                        "PATCH",
                        &format!("{}/items/{}", base(&bot_id), encode(&item_id)),
                        Some(body),
                    )
                    .and_then(|(_, b)| {
                        serde_json::from_str(&b).map_err(|e| ContextError::offline(e.to_string()))
                    })
                }
                Source::Fixtures(_) => Err(ContextError::offline("Saved responses are read only")),
            };
            ContextReply::ItemPatched { bot_id, result }
        }
        ContextCommand::DeleteItem { bot_id, item_id } => {
            let result = match source {
                Source::Daemon(client) => call(
                    client,
                    "DELETE",
                    &format!("{}/items/{}", base(&bot_id), encode(&item_id)),
                    None,
                )
                .map(|_| ()),
                Source::Fixtures(_) => Err(ContextError::offline("Saved responses are read only")),
            };
            ContextReply::ItemDeleted { bot_id, result }
        }
        ContextCommand::ListChanges {
            bot_id,
            limit,
            before,
            append,
        } => {
            let result = match source {
                Source::Daemon(client) => {
                    let cursor = before
                        .as_deref()
                        .map(|c| format!("&before={}", encode(c)))
                        .unwrap_or_default();
                    let path = format!("{}/changes?limit={limit}{cursor}", base(&bot_id));
                    call(client, "GET", &path, None)
                        .and_then(|(_, b)| parse_change_page(&b).map_err(ContextError::offline))
                }
                Source::Fixtures(dir) => {
                    let path = dir.join(format!("context_changes_{bot_id}.json"));
                    match std::fs::read_to_string(path) {
                        Ok(b) => parse_change_page(&b).map_err(ContextError::offline),
                        Err(_) => Ok(BotContextChangePage {
                            changes: Vec::new(),
                            next_cursor: None,
                            paged: true,
                        }),
                    }
                }
            };
            ContextReply::ChangesListed {
                bot_id,
                append,
                result,
            }
        }
        ContextCommand::UndoChange { bot_id, change_id } => {
            let result = match source {
                Source::Daemon(client) => call(
                    client,
                    "POST",
                    &format!("{}/changes/{}/undo", base(&bot_id), encode(&change_id)),
                    None,
                )
                .map(|_| ()),
                Source::Fixtures(_) => Err(ContextError::offline("Saved responses are read only")),
            };
            ContextReply::ChangeUndone {
                bot_id,
                change_id,
                result,
            }
        }
    }
}

/// Runs stamped context and live-compaction requests off the UI thread.
pub fn run(
    source: Source,
    rx: Receiver<StampedContextCommand>,
    deliver: impl Fn(StampedContextReply) + Send + Sync + 'static,
) {
    let deliver = std::sync::Arc::new(deliver);
    while let Ok(stamped) = rx.recv() {
        let source = source.clone();
        let deliver = deliver.clone();
        std::thread::spawn(move || {
            let reply = execute(&source, stamped.command);
            deliver(StampedContextReply {
                generation: stamped.generation,
                reply,
            });
        });
    }
}
