//! Map and reduce steps of a combine job that protect already-summarized
//! knowledge: briefings pass through verbatim, oversized input is synthesized in
//! groups instead of cut, and the result is checked against what went in.

use mahcode_agent::summary_guard::{
    Baseline, COMBINE_BRIEFING_BUDGET_CHARS, assess_retention, guarded_summary,
};
use mahcode_core::SessionId;

use crate::combine_input::{BRIEFING_CLOSE, BRIEFING_OPEN, CombineSource, strip_briefing_tags};
use crate::combine_summarizer::CombineSummarizer;
use crate::db_combine::CombineJobItemRecord;
use crate::{AppState, ServerError};

/// Largest input of one synthesis call (~50k tokens).
pub(crate) const SYNTHESIS_INPUT_MAX_CHARS: usize = 200_000;
const INDEX_HEADING: &str = "Source Sessions Index";

type Summary = (String, String, String);

/// One session's contribution. A briefing with nothing after it costs no model
/// call; otherwise only the unsummarized chunks are summarized and appended.
pub(crate) async fn summarize_source(
    summarizer: &dyn CombineSummarizer,
    state: &AppState,
    session_id: SessionId,
    model: &str,
    title: &str,
    created_at: &str,
    source: &CombineSource,
) -> Result<String, ServerError> {
    let mut parts = source.briefing.clone();
    let total = source.chunks.len();
    let mut later = Vec::with_capacity(total);
    for (index, chunk) in source.chunks.iter().enumerate() {
        let label = if total > 1 {
            format!("{title} (part {} of {total})", index + 1)
        } else {
            title.to_string()
        };
        let summary = summarizer
            .summarize_session(state, session_id, model, &label, created_at, chunk)
            .await?;
        later.push(strip_briefing_tags(&summary));
    }
    if !later.is_empty() {
        if !parts.is_empty() {
            parts.push("Later in this session:".to_string());
        }
        parts.extend(later);
    } else if parts.is_empty() {
        parts.push("(empty session)".to_string());
    }
    Ok(parts.join("\n\n"))
}

fn group_by_size(summaries: Vec<Summary>, max_chars: usize) -> Vec<Vec<Summary>> {
    let mut groups: Vec<Vec<Summary>> = Vec::new();
    let mut used = 0usize;
    for summary in summaries {
        let cost = summary.2.chars().count();
        match groups.last_mut() {
            Some(group) if used + cost <= max_chars => {
                group.push(summary);
                used += cost;
            }
            _ => {
                groups.push(vec![summary]);
                used = cost;
            }
        }
    }
    groups
}

/// Synthesize groups until everything fits one final call.
async fn fit_synthesis_input(
    summarizer: &dyn CombineSummarizer,
    state: &AppState,
    reference_session_id: SessionId,
    model: &str,
    mut summaries: Vec<Summary>,
    max_chars: usize,
) -> Result<Vec<Summary>, ServerError> {
    while summaries.iter().map(|s| s.2.chars().count()).sum::<usize>() > max_chars {
        let count = summaries.len();
        let groups = group_by_size(summaries, max_chars);
        if groups.len() == count {
            // Each is too large to share a call: send all of it, uncut.
            tracing::warn!(count, "combine input cannot be grouped further");
            return Ok(groups.into_iter().flatten().collect());
        }
        summaries = Vec::with_capacity(groups.len());
        for group in groups {
            if let [single] = group.as_slice() {
                summaries.push(single.clone());
                continue;
            }
            let text = summarizer
                .synthesize_collective(state, reference_session_id, model, &group, None)
                .await?;
            let title = format!("{} … {}", group[0].0, group[group.len() - 1].0);
            let created_at = group[group.len() - 1].1.clone();
            let wrapped = format!(
                "{BRIEFING_OPEN}\n{}\n{BRIEFING_CLOSE}",
                strip_briefing_tags(&text)
            );
            summaries.push((title, created_at, wrapped));
        }
    }
    Ok(summaries)
}

/// What each source put into the synthesis: every briefing block on its own,
/// and the session's own summarized part (identifiers only, since merging
/// sessions legitimately shortens it). `true` marks a briefing.
fn source_baselines<'a>(summaries: impl Iterator<Item = &'a str>) -> Vec<(String, bool)> {
    let mut baselines = Vec::new();
    for summary in summaries {
        let mut outside = String::new();
        let mut rest = summary;
        while let Some((before, after)) = rest.split_once(BRIEFING_OPEN) {
            let Some((body, tail)) = after.split_once(BRIEFING_CLOSE) else {
                break;
            };
            outside.push_str(before);
            baselines.push((body.trim().to_string(), true));
            rest = tail;
        }
        outside.push_str(rest);
        baselines.push((outside, false));
    }
    baselines
}

fn as_baselines(owned: &[(String, bool)]) -> Vec<Baseline<'_>> {
    owned
        .iter()
        .map(|(text, check_length)| Baseline {
            text,
            check_length: *check_length,
        })
        .collect()
}

/// The reduce step: one retry when any source lost content, then a
/// deterministic Source Sessions Index covering old entries and this job's
/// sources.
pub(crate) async fn synthesize(
    summarizer: &dyn CombineSummarizer,
    state: &AppState,
    reference_session_id: SessionId,
    model: &str,
    ordered: Vec<Summary>,
) -> Result<String, ServerError> {
    let owned = source_baselines(ordered.iter().map(|s| s.2.as_str()));
    let baselines = as_baselines(&owned);
    let sources: Vec<(String, String)> = ordered
        .iter()
        .map(|(title, created_at, _)| (title.clone(), created_at.clone()))
        .collect();
    let input = fit_synthesis_input(
        summarizer,
        state,
        reference_session_id,
        model,
        ordered,
        SYNTHESIS_INPUT_MAX_CHARS,
    )
    .await?;
    let input = input.as_slice();
    let guarded = guarded_summary(
        &baselines,
        COMBINE_BRIEFING_BUDGET_CHARS,
        |feedback| async move {
            summarizer
                .synthesize_collective(
                    state,
                    reference_session_id,
                    model,
                    input,
                    feedback.as_deref(),
                )
                .await
        },
    )
    .await?;
    let briefings: Vec<&str> = owned
        .iter()
        .filter(|(_, is_briefing)| *is_briefing)
        .map(|(text, _)| text.as_str())
        .collect();
    let text = carry_over_index(&strip_briefing_tags(&guarded.text), &briefings);
    Ok(list_sources(&text, &sources))
}

/// Why the sources of this briefing must be kept, if knowledge was lost.
pub(crate) fn retention_warning(
    items: &[CombineJobItemRecord],
    synthesized: &str,
) -> Option<String> {
    let owned = source_baselines(items.iter().filter_map(|i| i.summary_text.as_deref()));
    let loss = assess_retention(
        &as_baselines(&owned),
        synthesized,
        COMBINE_BRIEFING_BUDGET_CHARS,
    )?;
    Some(format!(
        "The combined briefing lost content from {} of its inputs ({} identifiers missing), so the source sessions were archived instead of deleted.",
        loss.failed_sources,
        loss.missing_identifiers.len()
    ))
}

fn is_index_heading(line: &str) -> bool {
    let line = line.trim();
    line.contains(INDEX_HEADING)
        && (line.starts_with('#') || line.starts_with("**") || line.ends_with(INDEX_HEADING))
}

fn is_index_entry(line: &str) -> bool {
    let line = line.trim_start();
    let list = line.starts_with("- ")
        || line.starts_with("* ")
        || line
            .split_once(". ")
            .is_some_and(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    let row =
        line.starts_with('|') && !line.contains("---") && !normalized(line).starts_with("session");
    list || row
}

/// `(line number, line)` of every entry under each index heading in `text`.
fn index_entries(text: &str) -> Vec<(usize, &str)> {
    let mut inside = false;
    let mut entries = Vec::new();
    for (number, line) in text.lines().enumerate() {
        if is_index_heading(line) {
            inside = true;
        } else if line.trim_start().starts_with('#') || line.trim() == "---" {
            inside = false;
        } else if inside && is_index_entry(line) {
            entries.push((number, line));
        }
    }
    entries
}

fn normalized(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The title part of an index entry, without list markers or its date.
fn entry_title(entry: &str) -> String {
    let body = entry
        .trim()
        .trim_start_matches(|c: char| !c.is_alphabetic())
        .replace("**", "");
    let end = [" (", " — ", " – ", " - ", " | ", ": "]
        .iter()
        .filter_map(|sep| body.find(sep))
        .min()
        .unwrap_or(body.len());
    normalized(&body[..end])
}

fn entry_date(entry: &str) -> Option<&str> {
    entry
        .split(|c: char| !(c.is_ascii_digit() || c == '-'))
        .find(|part| part.len() == 10 && part.as_bytes()[4] == b'-' && part.as_bytes()[7] == b'-')
}

/// Append the entries of earlier Source Sessions Indexes that `text` lost.
pub(crate) fn carry_over_index(text: &str, baselines: &[&str]) -> String {
    let listed = |entry: &str, others: &[&str]| {
        let title = entry_title(entry);
        let date = entry_date(entry);
        others.iter().any(|other| {
            normalized(other).contains(&title) && date.is_none_or(|d| other.contains(d))
        })
    };
    let present: Vec<&str> = index_entries(text).iter().map(|(_, l)| *l).collect();
    let mut missing: Vec<&str> = Vec::new();
    for baseline in baselines {
        for (_, entry) in index_entries(baseline) {
            if !listed(entry, &present) && !listed(entry, &missing) {
                missing.push(entry);
            }
        }
    }
    append_to_index(text, &missing)
}

/// Guarantee one index line per source session of this job, by title and date.
pub(crate) fn list_sources(text: &str, sources: &[(String, String)]) -> String {
    let mut unused: Vec<&str> = index_entries(text).iter().map(|(_, l)| *l).collect();
    let mut wanted: Vec<(String, &str)> = sources
        .iter()
        .map(|(title, created_at)| {
            let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
            (title, created_at.get(..10).unwrap_or(created_at))
        })
        .collect();
    // Longest first, so "Auth" cannot claim the line of "Auth follow-up".
    wanted.sort_by_key(|(title, _)| std::cmp::Reverse(title.len()));
    let mut missing = Vec::new();
    for (title, date) in wanted {
        let key = normalized(&title);
        let line = unused
            .iter()
            .position(|line| normalized(line).contains(&key) && line.contains(date));
        match line {
            Some(found) => {
                unused.remove(found);
            }
            None => missing.push(format!("- {title} ({date})")),
        }
    }
    let missing: Vec<&str> = missing.iter().map(String::as_str).collect();
    append_to_index(text, &missing)
}

fn append_to_index(text: &str, missing: &[&str]) -> String {
    if missing.is_empty() {
        return text.to_string();
    }
    let mut lines: Vec<&str> = text.lines().collect();
    let last_entry = index_entries(text).last().map(|&(number, _)| number);
    let heading = lines.iter().rposition(|line| is_index_heading(line));
    match last_entry.or(heading) {
        Some(after) => {
            lines.splice(after + 1..after + 1, missing.iter().copied());
        }
        None => {
            lines.extend(["", "**Source Sessions Index**"]);
            lines.extend(missing);
        }
    }
    lines.join("\n")
}

#[cfg(test)]
#[path = "combine_reduce_tests.rs"]
mod combine_reduce_tests;
