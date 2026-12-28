//! `bot_context_search`: a bot looking up its own facts that left the page, and
//! its own chat when no fact matches.
//!
//! Matching is done here rather than with FTS5 as `memories` does: a bot has a
//! few hundred facts, and FTS5 finds neither other word forms nor partial words
//! in both English and Russian.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use mahcode_core::Role;
use serde::Serialize;

use crate::AppState;
use crate::bot_context::{ContextChange, ContextItem};
use crate::db_bots::BotRecord;
use crate::error::ServerError;

pub(crate) const DEFAULT_LIMIT: usize = 5;
pub(crate) const MAX_LIMIT: usize = 10;
const CHAT_HITS: usize = 3;
const TEXT_CHARS: usize = 500;
const REASON_CHARS: usize = 160;
const SNIPPET_CHARS: usize = 240;
/// Changes read for earlier wordings, newest first.
const MAX_CHANGES: usize = 20_000;

/// Words that say nothing about what is being looked for.
const STOPWORDS: &str = "a an and are as at be been but by can did do does for from had has have how i \
    if in is it its me my no not of on or our should so than that the their them then there these they \
    this to was we were what when where which who why will with would you your about discussed \
    remember tell said \
    а без бы был была были было в во вот вы где да для до его ее если есть еще же за и из или им их \
    к как когда который ли мы на над нам нас не него нет ни но ну о об он она они оно от по под при \
    про с со так там то того только ты у уже чем что чтобы это этот я мне меня наш помнишь обсуждали \
    говорили какой какая какие";

#[derive(Debug, Default, Serialize)]
pub(crate) struct Found {
    /// The bot's chat, for `get_session_logs`.
    session_id: String,
    facts: Vec<Hit>,
    /// Messages of the chat, given when no fact matched: not checked facts.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    chat: Vec<ChatHit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hint: Option<&'static str>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Hit {
    item_id: String,
    section: String,
    text: String,
    /// `archived`, `done`, `outdated` or `earlier wording`.
    status: String,
    added: String,
    closed: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    /// What the item says now, for an earlier wording.
    #[serde(skip_serializing_if = "Option::is_none")]
    now: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_message_id: Option<String>,
    /// Pass as `around_index` to `get_session_logs`.
    #[serde(skip_serializing_if = "Option::is_none")]
    around_index: Option<usize>,
}

#[derive(Debug, Serialize)]
pub(crate) struct ChatHit {
    kind: &'static str,
    role: &'static str,
    date: String,
    snippet: String,
    around_index: usize,
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('ё', "е")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// The distinct words of a query worth looking for.
fn terms(query: &str) -> Vec<String> {
    let stop: HashSet<&str> = STOPWORDS.split_whitespace().collect();
    let mut seen = HashSet::new();
    words(query)
        .into_iter()
        .filter(|w| !stop.contains(w.as_str()))
        .filter(|w| w.chars().count() > 1 || w.chars().all(|c| c.is_ascii_digit()))
        .filter(|w| seen.insert(w.clone()))
        .collect()
}

/// How well a document word answers a query word, 0 to 1: the same word,
/// another form of it, or a part of it.
fn word_match(query: &str, word: &str) -> f64 {
    if query == word {
        return 1.0;
    }
    let (q, w) = (query.chars().count(), word.chars().count());
    let shared = query.chars().zip(word.chars()).take_while(|(a, b)| a == b).count();
    let short = q.min(w);
    let numeric = query.chars().any(|c| c.is_ascii_digit());
    if numeric {
        return 0.0;
    }
    // Endings differ by a letter or two, in English and in Russian.
    if short >= 4 && shared >= 4 && shared + 2 >= short {
        0.8
    } else if short == 3 && shared == 3 && q.abs_diff(w) <= 2 {
        0.7
    } else if q >= 4 && word.contains(query) {
        0.6
    } else {
        0.0
    }
}

/// `(document, score)` of the documents that answer the query, best first;
/// equal scores keep the order given.
pub(crate) fn rank(query: &str, documents: &[&str]) -> Vec<(usize, f64)> {
    let terms = terms(query);
    let documents: Vec<Vec<String>> = documents.iter().map(|d| words(d)).collect();
    let matches: Vec<Vec<f64>> = documents
        .iter()
        .map(|doc| {
            terms
                .iter()
                .map(|term| {
                    doc.iter()
                        .map(|word| word_match(term, word))
                        .fold(0.0, f64::max)
                })
                .collect()
        })
        .collect();
    let total = documents.len() as f64;
    let found_in: Vec<f64> = (0..terms.len())
        .map(|t| matches.iter().filter(|m| m[t] > 0.0).count() as f64)
        .collect();
    let rare = (total / 20.0).max(2.0);
    let mut ranked: Vec<(usize, f64)> = matches
        .iter()
        .enumerate()
        .filter_map(|(index, per_term)| {
            let hit: Vec<usize> = (0..terms.len()).filter(|&t| per_term[t] > 0.0).collect();
            // One common word among several is chance, not an answer.
            let enough = hit.len() >= 2
                || hit
                    .first()
                    .is_some_and(|&t| terms.len() == 1 || found_in[t] <= rare);
            if !enough {
                return None;
            }
            let sum: f64 = hit
                .iter()
                .map(|&t| {
                    let idf = (1.0 + (total - found_in[t] + 0.5) / (found_in[t] + 0.5)).ln();
                    idf * per_term[t]
                })
                .sum();
            let length = 1.0 + 0.2 * (1.0 + documents[index].len() as f64 / 40.0).ln();
            Some((index, sum / length))
        })
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    ranked
}

fn date(ms: i64) -> String {
    DateTime::<Utc>::from_timestamp_millis(ms).map_or_else(String::new, |at| {
        at.format("%Y-%m-%d").to_string()
    })
}

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let kept: String = text.chars().take(max - 1).collect();
    format!("{kept}…")
}

/// Why the item holds its closed status, and when it got it.
fn closing(item: &ContextItem, changes: &[ContextChange]) -> (Option<String>, i64) {
    let closed = changes.iter().find(|c| {
        !c.undone
            && c.item_id == item.id
            && c.after.as_ref().is_some_and(|a| a.status == item.status)
            && c.before.as_ref().is_none_or(|b| b.status != item.status)
    });
    let reason = match closed {
        _ if item.status == "archived" => Some("no room on the page".to_string()),
        Some(change) => change.quote.clone(),
        None => None,
    };
    (reason, closed.map_or(item.updated_at, |c| c.created_at))
}

/// One searchable fact: what it matches on and what it answers with.
struct Candidate {
    matched: String,
    hit: Hit,
}

/// Facts off the page, then wordings that merges, shortenings and updates
/// replaced. Deleted items and a person's own corrections stay out.
fn candidates(items: &[ContextItem], changes: &[ContextChange]) -> Vec<Candidate> {
    let hit = |item: &ContextItem, status: &str, closed: i64, reason: Option<String>| Hit {
        item_id: item.id.clone(),
        section: item.section.clone(),
        text: clip(&item.text, TEXT_CHARS),
        status: status.into(),
        added: date(item.created_at),
        closed: date(closed),
        reason: reason.map(|r| clip(&r, REASON_CHARS)),
        now: None,
        source_message_id: item.source_message_id.clone(),
        around_index: None,
    };
    let matched = |item: &ContextItem| {
        format!(
            "{} {}",
            item.text,
            item.source_quote.as_deref().unwrap_or_default()
        )
    };
    let mut out: Vec<Candidate> = items
        .iter()
        .rev()
        .filter(|item| item.status != "active")
        .map(|item| {
            let (reason, closed) = closing(item, changes);
            Candidate {
                matched: matched(item),
                hit: hit(item, &item.status, closed, reason),
            }
        })
        .collect();
    let current: HashMap<&str, &ContextItem> = items.iter().map(|i| (i.id.as_str(), i)).collect();
    let mut seen: HashSet<(&str, &str)> = items
        .iter()
        .map(|i| (i.id.as_str(), i.text.as_str()))
        .collect();
    for change in changes {
        let (Some(before), Some(after)) = (&change.before, &change.after) else {
            continue;
        };
        let Some(item) = current.get(change.item_id.as_str()) else {
            continue;
        };
        if change.undone
            || change.action != "update"
            || change.actor == "user"
            || before.text == after.text
            || !seen.insert((item.id.as_str(), before.text.as_str()))
        {
            continue;
        }
        let mut found = hit(before, "earlier wording", change.created_at, change.quote.clone());
        found.now = Some(if item.status == "active" {
            clip(&item.text, TEXT_CHARS)
        } else {
            format!("({}) {}", item.status, clip(&item.text, TEXT_CHARS))
        });
        out.push(Candidate {
            matched: matched(before),
            hit: found,
        });
    }
    out
}

/// The part of a message around the first word that matched.
fn snippet(content: &str, terms: &[String]) -> String {
    let flat: Vec<&str> = content.split_whitespace().collect();
    let at = flat
        .iter()
        .position(|raw| {
            words(raw)
                .iter()
                .any(|w| terms.iter().any(|t| word_match(t, w) > 0.0))
        })
        .unwrap_or(0);
    let from = at.saturating_sub(12);
    let lead = if from > 0 { "…" } else { "" };
    clip(&format!("{lead}{}", flat[from..].join(" ")), SNIPPET_CHARS)
}

/// A bot with a Bot Context gets the tool loaded, not only listed on demand:
/// otherwise it tries `memory_search`, which it has at hand, and stops there.
pub(crate) fn load_directly(
    state: &AppState,
    session_id: mahcode_core::SessionId,
    tools: &mut mahcode_core::tool::ToolRegistry,
    on_demand: &mut mahcode_core::tool_deferral::OnDemandSettings,
) {
    let bot = state.db.get_bot_by_session_id(&session_id).ok().flatten();
    if bot.is_some_and(|bot| bot.context_enabled) {
        let name = format!("{}bot_context_search", crate::native_mcp::PREFIX);
        on_demand.pinned.insert(name);
        tools.set_on_demand(on_demand.clone());
    }
}

/// Search the facts of `bot`, the caller, and its chat when none match.
pub(crate) fn search(
    state: &AppState,
    bot: &BotRecord,
    query: &str,
    limit: Option<u64>,
) -> Result<Found, ServerError> {
    let limit = limit.map_or(DEFAULT_LIMIT, |n| n as usize).clamp(1, MAX_LIMIT);
    let items = state.db.context_items(&bot.id)?;
    let changes = state.db.context_changes(&bot.id, MAX_CHANGES)?;
    let mut candidates = candidates(&items, &changes);
    let documents: Vec<&str> = candidates.iter().map(|c| c.matched.as_str()).collect();
    let ranked = rank(query, &documents);
    let messages = state.db.list_messages(&bot.session_id)?;
    let position: HashMap<String, usize> = messages
        .iter()
        .enumerate()
        .map(|(index, m)| (m.id.to_string(), index))
        .collect();
    let mut slots: Vec<Option<Candidate>> = candidates.drain(..).map(Some).collect();
    let mut shown = HashSet::new();
    let facts: Vec<Hit> = ranked
        .iter()
        .filter_map(|(index, _)| slots[*index].take())
        .map(|c| c.hit)
        // One hit an item, so its wordings cannot fill the answer.
        .filter(|hit| shown.insert(hit.item_id.clone()))
        .take(limit)
        .map(|mut hit| {
            hit.around_index = hit
                .source_message_id
                .as_ref()
                .and_then(|id| position.get(id).copied());
            hit
        })
        .collect();
    let mut chat = Vec::new();
    if facts.is_empty() {
        // The newest user message is the question being answered now.
        let asked = messages.iter().rposition(|m| m.role == Role::User);
        let said: Vec<(usize, &crate::db::MessageRecord)> = messages
            .iter()
            .enumerate()
            .rev()
            .filter(|(index, m)| {
                Some(*index) != asked
                    && matches!(m.role, Role::User | Role::Assistant)
                    && !m.content.trim().is_empty()
                    && crate::bot_context_extract::is_conversation(m.role, &m.content)
                    && !crate::bot_context::looks_like_secret(&m.content)
            })
            .collect();
        let documents: Vec<&str> = said.iter().map(|(_, m)| m.content.as_str()).collect();
        let terms = terms(query);
        chat = rank(query, &documents)
            .into_iter()
            .take(CHAT_HITS.min(limit))
            .map(|(index, _)| {
                let (at, message) = said[index];
                ChatHit {
                    kind: "chat message, not a checked fact",
                    role: if message.role == Role::User {
                        "user"
                    } else {
                        "assistant"
                    },
                    date: date(message.created_at.timestamp_millis()),
                    snippet: snippet(&message.content, &terms),
                    around_index: at,
                }
            })
            .collect();
    }
    let hint = facts.is_empty().then_some(
        "No fact matched. Facts are often written in English: search again with English words.",
    );
    Ok(Found {
        hint,
        session_id: bot.session_id.to_string(),
        facts,
        chat,
    })
}

#[cfg(test)]
#[path = "bot_context_search_tests.rs"]
mod tests;
