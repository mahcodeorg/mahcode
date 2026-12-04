use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use mahcode_core::{Message, SessionId, SystemEvent};
use mahcode_provider::{CompletionRequest, LlmProvider, StreamChunk};

use crate::AppState;
use crate::dispatch_provider::{parse_model_and_effort, resolve_provider_for_model};

const LLM_TITLE_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_TITLE_PROMPT_CHARS: usize = 500;

/// Returns true when `title` is a client/default placeholder that should be
/// replaced automatically on the first user message.
pub fn is_placeholder_title(title: Option<&str>) -> bool {
    let trimmed = title.unwrap_or("").trim();
    trimmed.eq_ignore_ascii_case("Interactive Session")
        || trimmed.eq_ignore_ascii_case("New session")
}

/// Immediately replaces a placeholder session title with a provisional title
/// derived from `user_content`, persists it to SQLite, and publishes
/// [`SystemEvent::SessionRenamed`] so connected clients update right away.
///
/// Returns `true` when `current_title` was a placeholder.
pub fn apply_provisional_title_if_placeholder(
    state: &AppState,
    session_id: SessionId,
    current_title: Option<&str>,
    user_content: &str,
) -> bool {
    if !is_placeholder_title(current_title) {
        return false;
    }
    let prov = smart_provisional_title(user_content);
    if !prov.is_empty() {
        let _ = state
            .db
            .update_session_title(&session_id, Some(prov.clone()));
        let _ = state.event_bus.publish(SystemEvent::SessionRenamed {
            session_id,
            title: prov,
        });
    }
    true
}

/// Resolves the provider and API model slug for a native titling request.
///
/// Keeps the `provider/` prefix when resolving the provider (so discovered
/// models like `opencode-go/deepseek-v4.1-flash#high` route to the right
/// endpoint/headers), then strips the prefix and effort suffix for the
/// upstream `CompletionRequest`.
pub(crate) fn resolve_title_provider_and_model(
    state: &AppState,
    model_id: Option<&str>,
) -> (Arc<dyn LlmProvider>, String) {
    let raw_model = model_id.unwrap_or("default");
    let (base_model_id, _) = parse_model_and_effort(raw_model);
    let provider = resolve_provider_for_model(state, &base_model_id);
    let api_model = base_model_id
        .split_once('/')
        .map_or(base_model_id.as_str(), |(_, slug)| slug)
        .to_string();
    (provider, api_model)
}

pub(crate) fn clean_generated_title(raw: &str) -> String {
    let first_line = raw.trim().lines().next().unwrap_or("").trim();
    let without_prefix = first_line
        .trim_matches('"')
        .trim_matches('\'')
        .trim_start_matches("Title:")
        .trim_start_matches("title:")
        .trim();
    without_prefix
        .trim_matches('"')
        .trim_matches('\'')
        .trim()
        .to_string()
}

fn prompt_excerpt(user_prompt: &str) -> &str {
    match user_prompt.char_indices().nth(MAX_TITLE_PROMPT_CHARS) {
        Some((idx, _)) => &user_prompt[..idx],
        None => user_prompt,
    }
}

/// Distills a prompt into a clean, human-readable provisional title on word boundaries,
/// stripping conversational filler and punctuation.
pub fn smart_provisional_title(prompt: &str) -> String {
    let mut text = prompt.trim();
    if let Some(rest) = text.strip_prefix("<USER_REQUEST>") {
        text = rest.trim();
    }
    if let Some(idx) = text.find("</USER_REQUEST>") {
        text = text[..idx].trim();
    }

    let fillers = [
        "now that's probably a ",
        "now that’s probably a ",
        "now that is probably a ",
        "can you please ",
        "can you ",
        "could you please ",
        "could you ",
        "let's fix a bug ",
        "let’s fix a bug ",
        "let's fix ",
        "let’s fix ",
        "let's implement ",
        "let’s implement ",
        "let's add ",
        "let’s add ",
        "let's build ",
        "let’s build ",
        "let's try to ",
        "let’s try to ",
        "let's ",
        "let’s ",
        "how do i ",
        "how do we ",
        "how to ",
        "what is the ",
        "what is ",
        "why does ",
        "why doesn't ",
        "why doesn’t ",
        "i want to ",
        "help me with ",
        "help me ",
        "please ",
    ];

    let mut cleaned = text.trim();
    let lower = cleaned.to_lowercase();
    for filler in fillers {
        if lower.starts_with(filler) {
            cleaned = cleaned[filler.len()..].trim();
            break;
        }
    }

    let mut words = Vec::new();
    let mut char_count = 0;
    for word in cleaned.split_whitespace() {
        let clean_word = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '-' && c != '_' && c != '\'');
        if clean_word.is_empty() {
            continue;
        }
        let lower_word = clean_word.to_lowercase();
        if (lower_word == "a" || lower_word == "an" || lower_word == "the") && !words.is_empty() {
            continue;
        }
        if char_count + clean_word.len() > 40 && !words.is_empty() {
            break;
        }
        words.push(clean_word);
        char_count += clean_word.len() + 1;
        if words.len() >= 6 {
            break;
        }
    }

    if words.is_empty() {
        return "New Session".to_string();
    }

    let mut out = String::new();
    for (i, word) in words.into_iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }

    out
}

/// Spawns a background task to generate a concise 3-5 word session title via LLM or CLI
/// and persist it to SQLite + publish `SessionRenamed`.
pub fn spawn_auto_title_task(
    state: AppState,
    session_id: SessionId,
    user_prompt: String,
    model_id: Option<String>,
) {
    tokio::spawn(async move {
        let fallback = smart_provisional_title(&user_prompt);

        let excerpt = prompt_excerpt(&user_prompt);

        let is_antigravity = model_id.as_deref().is_some_and(|m| m.starts_with("antigravity"));
        let mut title = String::new();

        if is_antigravity {
            if let Some(agy_bin) = crate::antigravity_discovery::find_agy_binary() {
                let prompt = format!(
                    "Generate a concise 3 to 5 word title for a conversation starting with: {excerpt}. Output ONLY the title, no quotes or prefixes."
                );
                let output = tokio::process::Command::new(agy_bin)
                    .arg("-p")
                    .arg(&prompt)
                    .arg("--dangerously-skip-permissions")
                    .output()
                    .await;
                if let Ok(res) = output {
                    if res.status.success() {
                        title = String::from_utf8_lossy(&res.stdout).to_string();
                    }
                }
            }
        }

        let is_claude_code = model_id.as_deref().is_some_and(|m| m.starts_with("claude-code") || m.starts_with("claude-cli"));
        if is_claude_code && let Some(claude_bin) = crate::dispatch_external::find_claude_binary() {
            let prompt = format!(
                "Generate a concise 3 to 5 word title for a conversation starting with: {excerpt}. Output ONLY the title, no quotes or prefixes."
            );
            let mut cmd = tokio::process::Command::new(claude_bin);
            crate::claude_auth::apply(&mut cmd).await;
            let output = cmd
                .arg("-p")
                .arg(&prompt)
                .arg("--model")
                .arg("haiku")
                .arg("--tools")
                .arg("")
                .stdin(std::process::Stdio::null())
                .output()
                .await;
            if let Ok(res) = output
                && res.status.success()
            {
                title = String::from_utf8_lossy(&res.stdout).to_string();
            }
        }

        if title.trim().is_empty() {
            let (provider, api_model) =
                resolve_title_provider_and_model(&state, model_id.as_deref());
            let prompt = format!(
                "Generate a concise 3 to 5 word title for a conversation starting with: {excerpt}. Output ONLY the title."
            );
            let request = CompletionRequest::new(&api_model, vec![Message::user(session_id, prompt)]);
            let stream_result = tokio::time::timeout(LLM_TITLE_TIMEOUT, async {
                let mut stream = provider.stream(&request).await?;
                let mut collected = String::new();
                while let Some(chunk) = stream.next().await {
                    match chunk {
                        Ok(StreamChunk::Content(delta)) => collected.push_str(&delta),
                        Ok(StreamChunk::Done(_)) => break,
                        Ok(_) => {}
                        Err(err) => {
                            tracing::debug!(%session_id, error = %err, "auto-title stream error");
                            break;
                        }
                    }
                }
                Ok::<String, mahcode_provider::ProviderError>(collected)
            })
            .await;

            match stream_result {
                Ok(Ok(collected)) => title = collected,
                Ok(Err(err)) => {
                    tracing::debug!(%session_id, model = %api_model, error = %err, "auto-title provider request failed");
                }
                Err(_) => {
                    tracing::debug!(%session_id, model = %api_model, "auto-title provider request timed out");
                }
            }
        }

        let mut clean_title = clean_generated_title(&title);

        if clean_title.is_empty() || clean_title.len() > 60 {
            clean_title = fallback.clone();
        }

        if !clean_title.is_empty() {
            // Respect manual user renames that happened while the background
            // titling request was in flight.
            let can_overwrite = match state.db.get_session(&session_id) {
                Ok(Some(record)) => {
                    let current = record.title.as_deref().unwrap_or("").trim();
                    current.is_empty()
                        || is_placeholder_title(Some(current))
                        || current == fallback
                }
                _ => true,
            };
            if can_overwrite {
                let _ = state.db.update_session_title(&session_id, Some(clean_title.clone()));
                let _ = state.event_bus.publish(SystemEvent::SessionRenamed {
                    session_id,
                    title: clean_title,
                });
            }
        }
    });
}

#[cfg(test)]
#[path = "session_titler_tests.rs"]
mod session_titler_tests;
