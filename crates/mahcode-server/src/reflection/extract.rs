//! LLM-based extraction of durable memory candidates from a session digest.

use serde::Deserialize;
use serde_json::Value;

use crate::AppState;
use crate::db_memories::{MemoryKind, MemoryScope};
use crate::error::ServerError;
use crate::reflection::call_reflection_llm;
use crate::reflection::digest::SessionDigest;
use crate::reflection::prompts::EXTRACT_SYSTEM_PROMPT;

const MAX_CANDIDATES: usize = 8;

/// A candidate memory extracted from a single session.
#[derive(Clone, Debug, PartialEq)]
pub struct MemoryCandidate {
    pub scope: MemoryScope,
    pub kind: MemoryKind,
    pub content: String,
    pub confidence: f64,
    pub evidence: String,
}

/// Output of running extraction on one session digest.
#[derive(Clone, Debug, PartialEq)]
pub struct ExtractOutput {
    pub candidates: Vec<MemoryCandidate>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
}

/// Strip markdown code fences (if any) and slice the outermost `{ ... }` JSON object.
pub(crate) fn extract_json_object(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    let unfenced = if let Some(rest) = trimmed.strip_prefix("```") {
        let after_lang = rest.find('\n').map_or(rest, |idx| &rest[idx + 1..]);
        after_lang.rsplit_once("```").map_or(after_lang, |(body, _)| body)
    } else {
        trimmed
    };
    let start = unfenced.find('{')?;
    let end = unfenced.rfind('}')?;
    (end >= start).then_some(&unfenced[start..=end])
}

#[derive(Deserialize)]
struct RawExtractEnvelope {
    #[serde(default)]
    candidates: Vec<Value>,
}

/// Parse an extraction LLM response into validated [`MemoryCandidate`]s,
/// ignoring individual malformed items rather than failing the whole batch.
pub fn parse_extract_response(raw: &str) -> Vec<MemoryCandidate> {
    let Some(json_slice) = extract_json_object(raw) else {
        return Vec::new();
    };
    let Ok(envelope) = serde_json::from_str::<RawExtractEnvelope>(json_slice) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for item in envelope.candidates {
        if out.len() >= MAX_CANDIDATES {
            break;
        }
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(scope_str) = obj.get("scope").and_then(Value::as_str) else {
            continue;
        };
        let Ok(scope) = MemoryScope::parse(scope_str) else {
            continue;
        };
        let Some(kind_str) = obj.get("kind").and_then(Value::as_str) else {
            continue;
        };
        let Ok(kind) = MemoryKind::parse(kind_str) else {
            continue;
        };
        let Some(content) = obj.get("content").and_then(Value::as_str).map(str::trim) else {
            continue;
        };
        if content.is_empty() {
            continue;
        }
        let confidence = obj
            .get("confidence")
            .and_then(Value::as_f64)
            .filter(|c| c.is_finite())
            .map_or(0.5, |c| c.clamp(0.0, 1.0));
        let evidence = obj
            .get("evidence")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string();

        out.push(MemoryCandidate {
            scope,
            kind,
            content: content.to_string(),
            confidence,
            evidence,
        });
    }
    out
}

/// Run the extraction LLM over `digest` and return validated candidates + token usage.
pub async fn extract_candidates(
    state: &AppState,
    model: &str,
    digest: &SessionDigest,
) -> Result<ExtractOutput, ServerError> {
    let user_prompt = format!(
        "Extract durable memory candidates from this session.\n\n{}",
        digest.text
    );
    let resp = call_reflection_llm(
        state,
        model,
        digest.session_id,
        EXTRACT_SYSTEM_PROMPT,
        &user_prompt,
    )
    .await?;
    Ok(ExtractOutput {
        candidates: parse_extract_response(&resp.text),
        input_tokens: resp.input_tokens,
        output_tokens: resp.output_tokens,
    })
}
