//! Map and reduce steps of a combine job that protect already-summarized
//! knowledge: briefings pass through verbatim, oversized input is synthesized in
//! groups instead of cut, and the result is checked against what went in.

use mahcode_agent::summary_guard::{
    COMBINE_BRIEFING_BUDGET_CHARS, assess_retention, guarded_summary,
};
use mahcode_core::SessionId;

use crate::combine_input::{
    BRIEFING_CLOSE, BRIEFING_OPEN, CombineSource, briefing_bodies, strip_briefing_tags,
};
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

/// The reduce step, with one retry when existing briefings lost content and a
/// deterministic carry-over of their session index.
pub(crate) async fn synthesize(
    summarizer: &dyn CombineSummarizer,
    state: &AppState,
    reference_session_id: SessionId,
    model: &str,
    ordered: Vec<Summary>,
) -> Result<String, ServerError> {
    let originals: Vec<String> = ordered
        .iter()
        .flat_map(|s| briefing_bodies(&s.2))
        .map(str::to_string)
        .collect();
    let baselines: Vec<&str> = originals.iter().map(String::as_str).collect();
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
    Ok(carry_over_index(
        &strip_briefing_tags(&guarded.text),
        &baselines,
    ))
}

/// Why the sources of this briefing must be kept, if knowledge was lost.
pub(crate) fn retention_warning(
    items: &[CombineJobItemRecord],
    synthesized: &str,
) -> Option<String> {
    let baselines: Vec<&str> = items
        .iter()
        .filter_map(|i| i.summary_text.as_deref())
        .flat_map(briefing_bodies)
        .collect();
    let loss = assess_retention(&baselines, synthesized, COMBINE_BRIEFING_BUDGET_CHARS)?;
    Some(format!(
        "The combined briefing lost content from earlier briefings ({} identifiers missing, {} characters against {}), so the source sessions were archived instead of deleted.",
        loss.missing_identifiers.len(),
        loss.candidate_chars,
        loss.baseline_chars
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
    let present = index_entries(text);
    let listed = |entry: &str, others: &[(usize, &str)]| {
        let title = entry_title(entry);
        let date = entry_date(entry);
        others.iter().any(|(_, other)| {
            normalized(other).contains(&title) && date.is_none_or(|d| other.contains(d))
        })
    };
    let mut missing: Vec<(usize, &str)> = Vec::new();
    for baseline in baselines {
        for (_, entry) in index_entries(baseline) {
            if !listed(entry, &present) && !listed(entry, &missing) {
                missing.push((0, entry));
            }
        }
    }
    if missing.is_empty() {
        return text.to_string();
    }
    let missing: Vec<&str> = missing.into_iter().map(|(_, e)| e).collect();
    let mut lines: Vec<&str> = text.lines().collect();
    match present.last() {
        Some(&(last, _)) => {
            lines.splice(last + 1..last + 1, missing);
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
