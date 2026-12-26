//! The LLM calls of a combine job, behind a trait so tests can fake them.

use async_trait::async_trait;
use mahcode_agent::summary_guard::with_summary_rules;
use mahcode_core::SessionId;

use crate::db_memories::MemoryScope;
use crate::reflection::call_combine_llm;
use crate::reflection::digest::SessionDigest;
use crate::reflection::extract::extract_candidates;
use crate::reflection::merge::{SessionCandidate, merge_scope_group};
use crate::{AppState, ServerError};

pub(crate) const SUMMARIZE_SYSTEM_PROMPT: &str = "\
You are summarizing one past coding session so it can be combined with other sessions \
from the same project into a single Collective Knowledge briefing.
Extract only durable, concrete facts in crisp markdown:
- **What was built/changed & how** (decisions, architecture, fixes)
- **Key files & commands** (exact paths, endpoints, scripts)
- **User preferences & decisions** (style, conventions, constraints)
- **Open threads & gotchas** (bugs, TODOs, caveats)
You may be given only part of a session. Do not invent details. Be dense: no filler, but \
never drop a concrete fact.";

pub(crate) const SYNTHESIZE_SYSTEM_PROMPT: &str = "\
You are cross-referencing chronological summaries of multiple coding sessions from the \
same project into one unified **Collective Knowledge** briefing for a fresh session.
Rules:
- Blocks wrapped in <existing-briefing> are knowledge that was already summarized. Treat \
  them as the base to enrich: keep every still-valid fact, identifier, path, decision, \
  preference and open thread from them.
- Deduplicate overlapping work cleanly.
- When two sessions disagree or changed an approach, prefer the newer session's date and \
  note what superseded what.
- Keep concrete file paths, commands, API shapes, conventions, and open threads.
- Do not repeat the <existing-briefing> tags in your output.
- End with a compact **Source Sessions Index** listing each session title and date, and \
  carry over every entry of any Source Sessions Index inside the existing briefings, so \
  the original sessions stay listed.";

/// Abstraction over LLM summarization, synthesis, and memory extraction so
/// unit tests can run the full pipeline deterministically without live API calls.
#[async_trait]
pub trait CombineSummarizer: Send + Sync {
    async fn summarize_session(
        &self,
        state: &AppState,
        session_id: SessionId,
        model: &str,
        title: &str,
        created_at: &str,
        transcript: &str,
    ) -> Result<String, ServerError>;

    /// `feedback` is set on the retry after a synthesis lost knowledge.
    async fn synthesize_collective(
        &self,
        state: &AppState,
        reference_session_id: SessionId,
        model: &str,
        ordered_summaries: &[(String, String, String)],
        feedback: Option<&str>,
    ) -> Result<String, ServerError>;

    async fn extract_and_save_memory(
        &self,
        state: &AppState,
        project_id: &str,
        model: &str,
        reference_session_id: SessionId,
        synthesized_text: &str,
    ) -> Result<(), ServerError>;
}

/// Default production implementation using the configured native utility model
/// and the existing `reflection` extraction/merge utilities.
pub struct LlmCombineSummarizer;

async fn complete(
    state: &AppState,
    model: &str,
    session_id: SessionId,
    system_prompt: &str,
    user_prompt: &str,
    empty_error: &str,
) -> Result<String, ServerError> {
    let system = with_summary_rules(system_prompt);
    let text = call_combine_llm(state, model, session_id, &system, user_prompt).await?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(ServerError::BadRequest(empty_error.into()));
    }
    Ok(trimmed.to_string())
}

#[async_trait]
impl CombineSummarizer for LlmCombineSummarizer {
    async fn summarize_session(
        &self,
        state: &AppState,
        session_id: SessionId,
        model: &str,
        title: &str,
        created_at: &str,
        transcript: &str,
    ) -> Result<String, ServerError> {
        let user_prompt =
            format!("Session: {title}\nCreated: {created_at}\n\nTranscript:\n{transcript}");
        complete(
            state,
            model,
            session_id,
            SUMMARIZE_SYSTEM_PROMPT,
            &user_prompt,
            "combine summarizer returned empty summary",
        )
        .await
    }

    async fn synthesize_collective(
        &self,
        state: &AppState,
        reference_session_id: SessionId,
        model: &str,
        ordered_summaries: &[(String, String, String)],
        feedback: Option<&str>,
    ) -> Result<String, ServerError> {
        let mut combined = ordered_summaries
            .iter()
            .enumerate()
            .map(|(idx, (title, created_at, summary))| {
                format!(
                    "### Session {}: {title} ({created_at})\n\n{summary}",
                    idx + 1
                )
            })
            .collect::<Vec<_>>()
            .join("\n\n---\n\n");
        if let Some(feedback) = feedback {
            combined.push_str(&format!("\n\n---\n\n{feedback}"));
        }
        complete(
            state,
            model,
            reference_session_id,
            SYNTHESIZE_SYSTEM_PROMPT,
            &combined,
            "combine synthesizer returned empty briefing",
        )
        .await
    }

    async fn extract_and_save_memory(
        &self,
        state: &AppState,
        project_id: &str,
        model: &str,
        reference_session_id: SessionId,
        synthesized_text: &str,
    ) -> Result<(), ServerError> {
        let project = state
            .db
            .get_project_by_id(project_id)?
            .ok_or_else(|| ServerError::NotFoundProject(project_id.to_string()))?;
        let digest = SessionDigest {
            session_id: reference_session_id,
            project_id: project.id.clone(),
            project_path: project.path.clone(),
            project_name: project.name.clone(),
            title: Some("Combined Sessions Briefing".to_string()),
            text: synthesized_text.to_string(),
            user_message_count: 1,
        };
        let extracted = extract_candidates(state, model, &digest).await?;
        if extracted.candidates.is_empty() {
            return Ok(());
        }
        // The runner passes a Private source as the reference when there is one.
        let private = state.db.sessions_section(&[reference_session_id])
            == crate::db_utility::Section::Private;
        let mut project_cands = Vec::new();
        let mut global_cands = Vec::new();
        for cand in extracted.candidates {
            let entry = SessionCandidate {
                session_id: reference_session_id,
                candidate: cand,
            };
            match entry.candidate.scope {
                MemoryScope::Project => project_cands.push(entry),
                MemoryScope::Global => global_cands.push(entry),
            }
        }
        if !project_cands.is_empty() {
            merge_scope_group(
                state,
                model,
                MemoryScope::Project,
                Some(project_id),
                &project_cands,
                private,
            )
            .await?;
        }
        if !global_cands.is_empty() {
            merge_scope_group(state, model, MemoryScope::Global, None, &global_cands, private)
                .await?;
        }
        Ok(())
    }
}
