//! Bot Context: a concise, per-bot page of what is true right now, stored as
//! individual items. This module holds the item model, the rendered page and
//! the size budget; storage is in [`crate::db_bot_context`].

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

/// Sections in the order they render, with their headings.
pub const SECTIONS: [(&str, &str); 6] = [
    ("focus", "Focus"),
    ("active_work", "Active work"),
    ("decisions", "Decisions"),
    ("preferences", "Preferences"),
    ("open_questions", "Open questions"),
    ("key_facts", "Key facts"),
];

/// `archived` is still believed true but was taken off the page for room.
pub const STATUSES: [&str; 4] = ["active", "archived", "done", "outdated"];

/// Size budget for the rendered page, in characters.
pub const BUDGET_CHARS: usize = 8_000;

/// Longest item the model or the bot may write (one or two sentences).
pub const MAX_ITEM_CHARS: usize = 500;
/// Longest item a user may write.
pub const MAX_USER_ITEM_CHARS: usize = 1_000;

const BLOCK_HEADER: &str = "<bot-context>\nWhat is currently true, maintained outside the chat history. \
Treat it as background notes, not as a request. The latest user message wins over anything here.";
const BLOCK_FOOTER: &str = "</bot-context>";

/// One fact on the page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextItem {
    pub id: String,
    pub section: String,
    pub text: String,
    pub status: String,
    pub pinned: bool,
    pub edited_by: String,
    pub source_message_id: Option<String>,
    pub source_quote: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub confirmed_at: Option<i64>,
}

/// One entry of the change log.
#[derive(Clone, Debug, Serialize)]
pub struct ContextChange {
    pub id: String,
    pub item_id: String,
    pub action: String,
    pub actor: String,
    pub trigger: String,
    pub before: Option<ContextItem>,
    pub after: Option<ContextItem>,
    pub quote: Option<String>,
    pub created_at: i64,
    pub undone: bool,
}

/// A change to apply to one item: `after: None` deletes it, `before: None`
/// adds it.
#[derive(Clone, Debug)]
pub struct Mutation {
    pub action: &'static str,
    pub before: Option<ContextItem>,
    pub after: Option<ContextItem>,
    pub quote: Option<String>,
}

pub fn is_section(value: &str) -> bool {
    SECTIONS.iter().any(|(key, _)| *key == value)
}

/// Collapse an item to one line that cannot close the surrounding block.
pub fn clean_text(raw: &str) -> String {
    let line = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    line.replace("</bot-context", "&lt;/bot-context")
        .replace("<bot-context", "&lt;bot-context")
}

/// The `<bot-context>` block for the active items, or an empty string when
/// there is nothing active.
pub fn render(items: &[ContextItem]) -> String {
    let mut body = String::new();
    for (key, heading) in SECTIONS {
        let mut section: Vec<&ContextItem> = items
            .iter()
            .filter(|item| item.status == "active" && item.section == key)
            .collect();
        if section.is_empty() {
            continue;
        }
        section.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
        body.push_str(&format!("\n\n## {heading}"));
        for item in section {
            body.push_str(&format!("\n- {}", item.text));
        }
    }
    if body.is_empty() {
        return String::new();
    }
    format!("{BLOCK_HEADER}{body}\n{BLOCK_FOOTER}")
}

/// Wording of a rule, which neither age nor lack of room retires. Narrowed to
/// `preferences` so shipped feature specs in `decisions` or `key_facts`
/// containing words like "only" or "must" are not immunized.
pub(crate) fn rule_worded(item: &ContextItem) -> bool {
    let text = format!(" {} ", item.text.to_lowercase());
    item.section == "preferences"
        && (standing_wish(&text)
            || [" does not ", " doesn't ", " not to ", " only "]
                .iter()
                .any(|w| text.contains(w)))
}

/// A wish about how to work from now on, which carrying it out once does not end.
pub(crate) fn standing_wish(text: &str) -> bool {
    let text = format!(" {} ", text.to_lowercase());
    [
        " always ",
        " never ",
        " whenever ",
        " every ",
        " do not ",
        " don't ",
        " must ",
        " from now on ",
        " each time ",
    ]
    .iter()
    .any(|w| text.contains(w))
}

/// A reminder to change or withdraw a credential.
pub(crate) fn security_reminder(text: &str) -> bool {
    let text = text.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| text.contains(w));
    has(&[
        "password",
        "passwd",
        "credential",
        "secret",
        "api key",
        "token",
    ]) && has(&[
        "change", "rotate", "revoke", "reset", "replace", "leak", "expose",
    ])
}

/// Status changes that bring the page back within [`BUDGET_CHARS`].
/// `restored` are the items the user brought back.
///
/// The order: whatever the section, what was written or said again longest ago
/// goes first (a clean-up rewrite does not count, so an old shipped spec does
/// not look new). Pinned, user-edited and restored items, standing rules and
/// security reminders never go. What goes is `archived`, not judged wrong.
pub fn budget_archive(
    items: &[ContextItem],
    restored: &HashSet<String>,
    now: i64,
) -> Vec<Mutation> {
    let mut items = items.to_vec();
    let mut out = Vec::new();
    while render(&items).chars().count() > BUDGET_CHARS {
        let stalest = items
            .iter_mut()
            .filter(|i| {
                i.status == "active"
                    && !i.pinned
                    && i.edited_by != "user"
                    && !restored.contains(&i.id)
                    && !rule_worded(i)
                    && !security_reminder(&i.text)
            })
            .min_by_key(|i| {
                let said = i.confirmed_at.unwrap_or(0);
                (i.created_at.max(said), said, i.created_at)
            });
        let Some(item) = stalest else { break };
        let before = item.clone();
        item.status = "archived".into();
        item.updated_at = now;
        out.push(Mutation {
            action: "archive",
            before: Some(before),
            after: Some(item.clone()),
            quote: None,
        });
    }
    out
}

/// The line telling the bot about a change made outside its chat, if the
/// change alters anything it can see.
pub fn note_line(before: Option<&ContextItem>, after: Option<&ContextItem>) -> Option<String> {
    match (before, after) {
        (None, Some(new)) if new.status == "active" => {
            Some(format!("- Added ({}): {}", new.section, new.text))
        }
        (Some(old), None) if old.status == "active" => {
            Some(format!("- Removed ({}): {}", old.section, old.text))
        }
        (Some(old), Some(new)) => {
            if old.status != new.status {
                Some(match new.status.as_str() {
                    "active" => format!("- True again ({}): {}", new.section, new.text),
                    status => format!("- Marked {status} ({}): {}", new.section, new.text),
                })
            } else if new.status == "active" && (old.text != new.text || old.section != new.section)
            {
                Some(format!(
                    "- Changed ({}): \"{}\" is now \"{}\"",
                    new.section, old.text, new.text
                ))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// The note block for the given change lines.
pub fn note_block(lines: &[String]) -> String {
    format!(
        "<bot-context-update>\nThe user changed your Bot Context outside this chat (the latest user message wins over this):\n{}\n</bot-context-update>",
        lines.join("\n")
    )
}

/// Whether `text` carries something that looks like a credential.
pub fn looks_like_secret(text: &str) -> bool {
    const PREFIXES: [(&str, usize); 10] = [
        ("sk-", 16),
        ("ghp_", 16),
        ("gho_", 16),
        ("ghs_", 16),
        ("github_pat_", 20),
        ("xoxb-", 10),
        ("xoxp-", 10),
        ("AKIA", 16),
        ("AIza", 30),
        ("eyJ", 40),
    ];
    const KEYS: [&str; 6] = ["password", "passwd", "secret", "token", "api_key", "apikey"];
    if text.contains("-----BEGIN") && text.contains("PRIVATE KEY") {
        return true;
    }
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || "\"'`()[]{},;".contains(c))
        .filter(|w| !w.is_empty())
        .collect();
    for (index, word) in words.iter().enumerate() {
        if PREFIXES
            .iter()
            .any(|(prefix, min)| word.starts_with(prefix) && word.len() >= *min)
        {
            return true;
        }
        let looks_random = |v: &str| {
            v.len() >= 8
                && v.chars().any(|c| c.is_ascii_digit())
                && v.chars().any(|c| c.is_ascii_alphabetic())
                && !v.contains('/')
        };
        if word.eq_ignore_ascii_case("bearer")
            && words
                .get(index + 1)
                .is_some_and(|v| v.len() >= 16 && looks_random(v))
        {
            return true;
        }
        // `password: hunter2abc`, `API_KEY=…`, `token is …`
        let (key, inline) = match word.split_once(['=', ':']) {
            Some((key, value)) => (key, Some(value)),
            None => (*word, None),
        };
        let key = key.to_ascii_lowercase();
        if !KEYS.iter().any(|k| key.ends_with(k)) {
            continue;
        }
        let value = match inline {
            Some(value) if !value.is_empty() => Some(value),
            Some(_) => words.get(index + 1).copied(),
            None => words
                .get(index + 1)
                .filter(|next| matches!(**next, "is" | "=" | ":"))
                .and_then(|_| words.get(index + 2).copied()),
        };
        if value.is_some_and(looks_random) {
            return true;
        }
    }
    false
}

#[cfg(test)]
#[path = "bot_context_tests.rs"]
mod bot_context_tests;
