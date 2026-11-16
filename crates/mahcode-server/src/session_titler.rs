use futures_util::StreamExt;
use mahcode_core::{Message, SessionId, SystemEvent};
use mahcode_provider::{CompletionRequest, StreamChunk};
use crate::AppState;
use crate::dispatch_provider::resolve_provider_for_model;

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

        let is_antigravity = model_id.as_deref().is_some_and(|m| m.starts_with("antigravity"));
        let mut title = String::new();

        if is_antigravity {
            if let Some(agy_bin) = crate::antigravity_discovery::find_agy_binary() {
                let prompt = format!(
                    "Generate a concise 3 to 5 word title for a conversation starting with: {}. Output ONLY the title, no quotes or prefixes.",
                    user_prompt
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
                "Generate a concise 3 to 5 word title for a conversation starting with: {user_prompt}. Output ONLY the title, no quotes or prefixes."
            );
            let output = tokio::process::Command::new(claude_bin)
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
            let model = model_id.as_deref().unwrap_or("default");
            let provider = resolve_provider_for_model(&state, model);
            let prompt = format!(
                "Generate a concise 3 to 5 word title for a conversation starting with: {user_prompt}. Output ONLY the title."
            );
            let request = CompletionRequest::new(model, vec![Message::user(session_id, prompt)]);
            if let Ok(mut stream) = provider.stream(&request).await {
                while let Some(chunk) = stream.next().await {
                    match chunk {
                        Ok(StreamChunk::Content(delta)) => title.push_str(&delta),
                        Ok(StreamChunk::Done(_)) => break,
                        Ok(_) => {}
                        Err(_) => break,
                    }
                }
            }
        }

        let mut clean_title = title
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches('"')
            .trim_matches('\'')
            .trim_start_matches("Title:")
            .trim_start_matches("title:")
            .trim()
            .to_string();

        if clean_title.is_empty() || clean_title.len() > 60 {
            clean_title = fallback;
        }

        if !clean_title.is_empty() {
            let _ = state.db.update_session_title(&session_id, Some(clean_title.clone()));
            let _ = state.event_bus.publish(SystemEvent::SessionRenamed {
                session_id,
                title: clean_title,
            });
        }
    });
}

#[cfg(test)]
#[path = "session_titler_tests.rs"]
mod session_titler_tests;
