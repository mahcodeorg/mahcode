//! Shared safety net for every summarizer: the preservation rules added to
//! requests, and a pure check that a new summary did not lose its baseline.
//!
//! A *baseline* is knowledge that was already summarized once (a checkpoint or a
//! handoff / combined briefing). A summarizer may ignore the prompt rules, so
//! [`guarded_summary`] retries once when the result shrank drastically or lost
//! many concrete identifiers, and [`with_carry_over`] keeps the baseline content
//! when the retry is no better.

use std::collections::BTreeSet;
use std::future::Future;

use mahcode_core::{Message, Role};

use crate::system_prompts::{CHECKPOINT_BUDGET_RULE, SHARED_SUMMARY_RULES};

/// Generous size budget of one rolling checkpoint. Live checkpoints are about
/// 2.5k tokens, so this leaves ~4x headroom to grow, while staying near 5% of a
/// 200k context: together with the 30k-token verbatim tail a compacted session
/// restarts at roughly 20% of the window, far from the next compaction.
pub const CHECKPOINT_BUDGET_TOKENS: usize = 10_000;
/// [`CHECKPOINT_BUDGET_TOKENS`] in characters (four per token).
pub const CHECKPOINT_BUDGET_CHARS: usize = CHECKPOINT_BUDGET_TOKENS * 4;
/// Budget of a combined briefing, which merges many sessions.
pub const COMBINE_BRIEFING_BUDGET_CHARS: usize = CHECKPOINT_BUDGET_CHARS * 2;
/// Baselines shorter than this are too small to judge by length.
pub const MIN_BASELINE_CHARS: usize = 2_000;
/// A result below this share of the baseline (or budget) length is drastic.
/// Rewriting tightly and dropping resolved items rarely removes over 40%.
pub const MIN_LENGTH_RATIO: f64 = 0.6;
/// Fewer distinct identifiers than this give a too noisy retention ratio.
pub const MIN_IDENTIFIERS: usize = 8;
/// Minimum share of baseline identifiers a result must still contain. Up to 40%
/// may go, so dropping old resolved work does not trip the check.
pub const MIN_IDENTIFIER_RETENTION: f64 = 0.6;
/// With at least this many identifiers, losing every one of them is a loss even
/// below [`MIN_IDENTIFIERS`]: that source is gone from the result.
pub const MIN_IDENTIFIERS_FOR_WIPEOUT: usize = 3;
/// Carried-over content allowed even when the new summary already fills the budget.
pub const MIN_CARRY_OVER_CHARS: usize = 4_000;

const MAX_FEEDBACK_IDENTIFIERS: usize = 200;
const CARRY_OVER_HEADING: &str = "### Carried over from the previous checkpoint";
const ELLIPSIS: &str = "...";

/// Start of the user message that precedes a `/handoff` briefing.
pub const HANDOFF_SEED_PREFIX: &str = "Session handoff from `";
/// Start of the user message that precedes a combined-sessions briefing.
pub const COMBINE_SEED_PREFIX: &str = "Combined Collective Knowledge briefing from ";

const CHECKPOINT_TAGS: [(&str, &str); 2] = [
    ("<conversation-checkpoint>", "</conversation-checkpoint>"),
    ("<compacted-history>", "</compacted-history>"),
];

/// Append the shared preservation rules to a summarizer system prompt.
pub fn with_summary_rules(prompt: &str) -> String {
    format!("{prompt}\n\n{SHARED_SUMMARY_RULES}")
}

/// [`with_summary_rules`] plus the checkpoint size budget.
pub fn with_checkpoint_rules(prompt: &str) -> String {
    format!("{prompt}\n\n{SHARED_SUMMARY_RULES}\n\n{CHECKPOINT_BUDGET_RULE}")
}

/// Body of a system message holding a checkpoint, if `message` is one.
pub fn checkpoint_body(message: &Message) -> Option<&str> {
    if message.role != Role::System {
        return None;
    }
    let content = message.content.trim();
    CHECKPOINT_TAGS.iter().find_map(|(open, close)| {
        let body = content.strip_prefix(open)?;
        Some(body.strip_suffix(close).unwrap_or(body).trim())
    })
}

/// The already-summarized knowledge contained in `messages`: the latest
/// checkpoint, else a leading handoff or combine briefing.
pub fn baseline_from_messages(messages: &[Message]) -> Option<String> {
    if let Some(body) = messages.iter().rev().find_map(checkpoint_body) {
        return Some(body.to_string());
    }
    let seed = messages.iter().position(|m| m.role == Role::User)?;
    let content = &messages[seed].content;
    if !content.starts_with(HANDOFF_SEED_PREFIX) && !content.starts_with(COMBINE_SEED_PREFIX) {
        return None;
    }
    messages[seed + 1..]
        .iter()
        .find(|m| m.role == Role::Assistant && !m.content.trim().is_empty())
        .map(|m| m.content.trim().to_string())
}

fn is_uuid(token: &str) -> bool {
    token.len() == 36
        && token.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

fn is_sha(token: &str) -> bool {
    (7..=40).contains(&token.len())
        && token.bytes().all(|b| b.is_ascii_hexdigit())
        && token.bytes().any(|b| b.is_ascii_digit())
        && token.bytes().any(|b| b.is_ascii_alphabetic())
}

fn is_path(token: &str) -> bool {
    const EXTENSIONS: [&str; 14] = [
        ".rs", ".ts", ".tsx", ".js", ".json", ".toml", ".md", ".sh", ".py", ".yml", ".yaml",
        ".sql", ".css", ".db",
    ];
    if token.len() < 4 || !token.bytes().any(|b| b.is_ascii_alphabetic()) {
        return false;
    }
    if EXTENSIONS.iter().any(|ext| token.ends_with(ext)) {
        return true;
    }
    token.contains('/')
        && (token.starts_with("~/")
            || token.starts_with("./")
            || token.matches('/').count() >= 2
            || token
                .rsplit('/')
                .next()
                .is_some_and(|last| last.contains('.')))
}

/// Concrete identifiers in `text`: paths and URLs, commit SHAs and UUIDs.
pub fn extract_identifiers(text: &str) -> BTreeSet<String> {
    text.split(|c: char| c.is_whitespace() || "`()[]{}<>,;\"'*|=".contains(c))
        .flat_map(|token| {
            if token.contains("://") {
                vec![token]
            } else {
                token.split(':').collect()
            }
        })
        .map(|token| token.trim_end_matches(['.', '!', '?', ':']))
        .filter(|token| is_uuid(token) || is_sha(token) || is_path(token))
        .map(str::to_string)
        .collect()
}

fn mentions(text: &str, identifier: &str) -> bool {
    text.contains(identifier)
        || (is_sha(identifier) && text.contains(&identifier[..7]))
        || (is_uuid(identifier) && text.contains(&identifier[..8]))
}

/// One piece of already-summarized knowledge a result must preserve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Baseline<'a> {
    pub text: &'a str,
    /// Off for a per-session summary, which deduplication may legitimately
    /// shrink; its identifiers are still checked.
    pub check_length: bool,
}

impl<'a> Baseline<'a> {
    /// A checkpoint or briefing: its length and identifiers must survive.
    pub fn whole(text: &'a str) -> Self {
        Self {
            text,
            check_length: true,
        }
    }

    pub fn identifiers_only(text: &'a str) -> Self {
        Self {
            text,
            check_length: false,
        }
    }
}

/// How a candidate summary fell short of its baselines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetentionLoss {
    /// Baselines that lost too much.
    pub failed_sources: usize,
    /// Length of the largest of those.
    pub baseline_chars: usize,
    pub candidate_chars: usize,
    /// Identifiers they had and the candidate lacks.
    pub missing_identifiers: Vec<String>,
}

/// `Some` when any single baseline lost too much: the candidate is drastically
/// shorter than it, or lost many (or all) of its identifiers. Both limits relax
/// when the baselines together exceed `budget_chars`, since condensing is then
/// expected. Baselines are judged one by one so a large one cannot hide the
/// loss of a small one.
pub fn assess_retention(
    baselines: &[Baseline<'_>],
    candidate: &str,
    budget_chars: usize,
) -> Option<RetentionLoss> {
    let total: usize = baselines.iter().map(|b| b.text.chars().count()).sum();
    let scale = if total > budget_chars {
        budget_chars as f64 / total as f64
    } else {
        1.0
    };
    let candidate_chars = candidate.chars().count();
    let mut failed_sources = 0;
    let mut baseline_chars = 0;
    let mut missing_identifiers = BTreeSet::new();

    for baseline in baselines {
        let length = baseline.text.chars().count();
        let identifiers = extract_identifiers(baseline.text);
        let missing: Vec<&String> = identifiers
            .iter()
            .filter(|id| !mentions(candidate, id))
            .collect();
        let retained = identifiers.len() - missing.len();

        let expected = length.min(budget_chars) as f64;
        let too_short = baseline.check_length
            && length >= MIN_BASELINE_CHARS
            && (candidate_chars as f64) < expected * MIN_LENGTH_RATIO;
        let lost_many = identifiers.len() >= MIN_IDENTIFIERS
            && (retained as f64) < identifiers.len() as f64 * MIN_IDENTIFIER_RETENTION * scale;
        let wiped_out = identifiers.len() >= MIN_IDENTIFIERS_FOR_WIPEOUT && retained == 0;

        if too_short || lost_many || wiped_out {
            failed_sources += 1;
            baseline_chars = baseline_chars.max(length);
            missing_identifiers.extend(missing.into_iter().cloned());
        }
    }

    (failed_sources > 0).then_some(RetentionLoss {
        failed_sources,
        baseline_chars,
        candidate_chars,
        missing_identifiers: missing_identifiers.into_iter().collect(),
    })
}

/// Whether the retry is at least as good as the first attempt: no loss at all,
/// else fewer damaged sources, then fewer missing identifiers, then not shorter.
fn retry_is_better(first: &RetentionLoss, retry: Option<&RetentionLoss>) -> bool {
    let rank = |loss: &RetentionLoss| {
        (
            loss.failed_sources,
            loss.missing_identifiers.len(),
            std::cmp::Reverse(loss.candidate_chars),
        )
    };
    retry.is_none_or(|retry| rank(retry) <= rank(first))
}

/// Explicit instructions for the single retry.
pub fn retry_feedback(loss: &RetentionLoss) -> String {
    let mut out = format!(
        "Your previous attempt lost information from the existing checkpoint/briefing: it had {} characters, and the largest source it shortchanged has {}.",
        loss.candidate_chars, loss.baseline_chars
    );
    if !loss.missing_identifiers.is_empty() {
        let listed: Vec<&str> = loss
            .missing_identifiers
            .iter()
            .take(MAX_FEEDBACK_IDENTIFIERS)
            .map(String::as_str)
            .collect();
        out.push_str(&format!(
            "\nThese identifiers are missing: {}",
            listed.join(", ")
        ));
        let more = loss.missing_identifiers.len() - listed.len();
        if more > 0 {
            out.push_str(&format!(" (and {more} more)"));
        }
    }
    out.push_str("\nWrite the complete document again, keeping the baseline content and restoring every still-relevant item. Leave out only what is superseded, resolved with no lasting relevance, or very old and irrelevant.");
    out
}

fn tail_chars(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    if max_chars <= ELLIPSIS.len() {
        return ELLIPSIS[..max_chars].to_string();
    }
    let tail: String = text
        .chars()
        .skip(count - (max_chars - ELLIPSIS.len()))
        .collect();
    format!("{ELLIPSIS}{tail}")
}

/// Shorten `text` to about `max_chars` by whole lines, keeping first the lines
/// carrying identifiers, then decisions / preferences / open items, then the
/// newest of the rest. Output starts with `...` when anything was left out.
pub fn condense(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut in_standing_section = false;
    let mut ranked: Vec<(u8, usize, &str)> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        if line.trim_start().starts_with('#') {
            let heading = line.to_ascii_lowercase();
            in_standing_section = ["decision", "preference", "constraint", "open", "blocker"]
                .iter()
                .any(|word| heading.contains(word));
        }
        let rank = if !extract_identifiers(line).is_empty() {
            0
        } else if in_standing_section {
            1
        } else {
            2
        };
        ranked.push((rank, index, line));
    }
    ranked.sort_by_key(|&(rank, index, _)| (rank, std::cmp::Reverse(index)));

    let mut used = ELLIPSIS.len() + 1;
    let mut kept: Vec<(usize, &str)> = Vec::new();
    for (_, index, line) in ranked {
        let cost = line.chars().count() + 1;
        if used + cost <= max_chars {
            used += cost;
            kept.push((index, line));
        }
    }
    if kept.is_empty() {
        return tail_chars(text, max_chars);
    }
    kept.sort_by_key(|&(index, _)| index);
    let lines: Vec<&str> = kept.into_iter().map(|(_, line)| line).collect();
    format!("{ELLIPSIS}\n{}", lines.join("\n"))
}

/// Append the baseline lines `candidate` no longer has, condensed to what is
/// left of `budget_chars` (at least a small reserve), so nothing vanishes
/// silently while the checkpoint stays bounded.
pub fn with_carry_over(candidate: &str, baseline: &str, budget_chars: usize) -> String {
    let lost: Vec<&str> = baseline
        .lines()
        .filter(|line| {
            let line = line.trim();
            !line.is_empty() && line != CARRY_OVER_HEADING && !candidate.contains(line)
        })
        .collect();
    if lost.is_empty() {
        return candidate.to_string();
    }
    let room = budget_chars
        .saturating_sub(candidate.chars().count())
        .max(MIN_CARRY_OVER_CHARS.min(budget_chars / 4));
    let carried = condense(&lost.join("\n"), room);
    format!("{candidate}\n\n{CARRY_OVER_HEADING}\n{carried}")
}

/// A summary and, when it still lost baseline content after the retry, how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuardedSummary {
    pub text: String,
    pub loss: Option<RetentionLoss>,
}

/// Run `call` (given retry feedback, `None` first) and retry once when the
/// result loses baseline content, keeping the better of the two. A failed retry
/// keeps the first result.
pub async fn guarded_summary<F, Fut, E>(
    baselines: &[Baseline<'_>],
    budget_chars: usize,
    mut call: F,
) -> Result<GuardedSummary, E>
where
    F: FnMut(Option<String>) -> Fut,
    Fut: Future<Output = Result<String, E>>,
{
    let first = call(None).await?;
    let Some(loss) = assess_retention(baselines, &first, budget_chars) else {
        return Ok(GuardedSummary {
            text: first,
            loss: None,
        });
    };
    tracing::warn!(
        sources = loss.failed_sources,
        baseline_chars = loss.baseline_chars,
        candidate_chars = loss.candidate_chars,
        missing = loss.missing_identifiers.len(),
        "summary lost baseline content; retrying once"
    );
    if let Ok(second) = call(Some(retry_feedback(&loss))).await {
        let second_loss = assess_retention(baselines, &second, budget_chars);
        if retry_is_better(&loss, second_loss.as_ref()) {
            return Ok(GuardedSummary {
                text: second,
                loss: second_loss,
            });
        }
    }
    Ok(GuardedSummary {
        text: first,
        loss: Some(loss),
    })
}
