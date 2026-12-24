//! Automatic compaction before an assembled request is sent to a provider.

use std::sync::Arc;

use mahcode_core::{Message, SystemEvent};
use mahcode_provider::CompletionRequest;

use super::{CancellationToken, SessionRunner};
use crate::compaction_config::CompactionSettings;
use crate::compactor::{CompactionTrigger, CompactorConfig, ContextCompactor};
use crate::context::ContextAssembler;
use crate::error::AgentError;
use crate::retry::RetryPolicy;

/// The synthetic user turn that resumes a task after compaction.
pub const EPHEMERAL_CONTINUATION: &str = "Continue the active task from the compacted checkpoint. Rehydrate relevant details and resume the recent work.";

impl SessionRunner {
    pub(super) async fn assemble_request_with_compaction(
        &mut self,
        cancel_token: &CancellationToken,
    ) -> Result<CompletionRequest, AgentError> {
        let tools = self.tool_definitions();
        let mut request = self
            .context_assembler
            .assemble_unchecked(&self.session, &tools)?;
        let ephemeral_turn = add_ephemeral_conversation_turn(
            &mut request,
            self.context_assembler.messages(),
            self.session.id,
        );
        let current_tokens = ContextAssembler::estimate_request_tokens(&request);

        let settings = match (&self.compaction_settings, &self.compaction_settings_error) {
            (Some(settings), _) => settings.clone(),
            (_, Some(error)) => {
                self.compaction_diagnostic(error.clone());
                return self.validate_request_or_return(request, ephemeral_turn);
            }
            _ => CompactionSettings::default(),
        };
        let Some(threshold) = settings.context_limit.or_else(|| {
            self.model_context_window_tokens
                .map(|window| window.saturating_mul(80) / 100)
        }) else {
            // The model may be explicitly configured without context metadata.
            // Skip automatic compaction quietly in that case; emitting an error
            // here once per runner would otherwise spam one diagnostic every turn.
            return self.validate_request_or_return(request, ephemeral_turn);
        };
        let model_limit = self.model_context_window_tokens;
        if current_tokens <= threshold && model_limit.is_none_or(|limit| current_tokens <= limit) {
            return self.validate_request_or_return(request, ephemeral_turn);
        }

        if self.compaction_attempted_for_context {
            self.compaction_diagnostic(
                "automatic compaction was already attempted for this unchanged context; preserving the original request".into(),
            );
            return self.validate_request_or_return(request, ephemeral_turn);
        }

        let provider = if let Some(model) = settings.model.as_deref() {
            match self
                .compaction_provider_resolver
                .as_ref()
                .and_then(|resolver| resolver(model))
            {
                Some(provider) => provider,
                None => {
                    self.compaction_diagnostic(format!(
                        "automatic compaction skipped: configured model `{model}` has no provider resolver"
                    ));
                    return self.validate_request_or_return(request, ephemeral_turn);
                }
            }
        } else {
            Arc::clone(&self.provider)
        };

        self.compaction_attempted_for_context = true;
        let mut bounded_history = self.context_assembler.messages().to_vec();
        ContextAssembler::bound_tool_history(&mut bounded_history);
        let mut candidate_session = self.session.clone();
        candidate_session.messages = bounded_history;
        // Start and completion are published below; the compactor only streams.
        let senders = self.sender_lookup.as_ref().map(|lookup| lookup());
        let compactor = ContextCompactor::new()
            .with_progress_bus(self.event_bus.clone())
            .with_retry_policy(RetryPolicy::new(self.config.max_provider_retries))
            .with_senders(senders.unwrap_or_default());
        let compactor_config = CompactorConfig {
            token_threshold: threshold,
            keep_recent_messages: 0,
            custom_prompt: settings.prompt,
        };
        let compaction_request_model = settings
            .model
            .as_deref()
            .map(|model| model.split_once('/').map_or(model, |(_, name)| name))
            .or_else(|| self.context_assembler.model());
        // Drops the card's record on every exit, including the failures below.
        let _progress = self.event_bus.compaction_scope(self.session.id);
        let _ = self.event_bus.publish(SystemEvent::CompactionStarted {
            session_id: self.session.id,
        });
        let result = match compactor
            .compact_with_trigger_and_model(
                &mut candidate_session,
                provider,
                &compactor_config,
                cancel_token.clone(),
                CompactionTrigger::Automatic,
                compaction_request_model,
            )
            .await
        {
            Ok(result) if !result.checkpoint.is_empty() => result,
            Ok(_) => return self.validate_request_or_return(request, ephemeral_turn),
            Err(error) => {
                self.compaction_diagnostic(format!("automatic compaction failed: {error}"));
                return self.validate_request_or_return(request, ephemeral_turn);
            }
        };

        let continuation = Message::system(
            self.session.id,
            "Automatic context compaction occurred. Rehydrate the relevant details from the continuation checkpoint and recent messages, then continue the active task from its current state. This instruction is additive to your existing profile and system instructions.",
        );
        let mut candidate_messages = candidate_session.messages;
        candidate_messages.push(continuation.clone());
        let mut candidate_assembler = self
            .context_assembler
            .clone()
            .with_messages(candidate_messages.clone());
        let mut candidate_request =
            match candidate_assembler.assemble_unchecked(&self.session, &tools) {
                Ok(request) => request,
                Err(error) => {
                    self.compaction_diagnostic(format!(
                        "automatic compaction candidate could not be assembled: {error}"
                    ));
                    return self.validate_request_or_return(request, ephemeral_turn);
                }
            };
        let candidate_ephemeral_turn = add_ephemeral_conversation_turn(
            &mut candidate_request,
            candidate_assembler.messages(),
            self.session.id,
        );
        if let Some((message, index)) = &candidate_ephemeral_turn {
            candidate_assembler.insert_message(*index, message.clone());
        }
        let candidate_tokens = ContextAssembler::estimate_request_tokens(&candidate_request);
        if candidate_tokens >= current_tokens
            || candidate_tokens >= threshold
            || model_limit.is_some_and(|limit| candidate_tokens >= limit)
        {
            self.compaction_diagnostic(format!(
                "automatic compaction did not reduce the assembled request below its safe limit (before {current_tokens}, after {candidate_tokens}, threshold {threshold})"
            ));
            return self.validate_request_or_return(request, ephemeral_turn);
        }
        if let Err(error) = candidate_assembler.validate_request(&candidate_request) {
            self.compaction_diagnostic(format!(
                "automatic compaction candidate remains over the configured request budget: {error}"
            ));
            return self.validate_request_or_return(request, ephemeral_turn);
        }

        let checkpoint_message = candidate_messages
            .iter()
            .find(|message| {
                message.role == mahcode_core::Role::System
                    && message.content.starts_with("<conversation-checkpoint>")
            })
            .cloned();
        let Some(checkpoint_message) = checkpoint_message else {
            self.compaction_diagnostic("automatic compaction produced no checkpoint anchor".into());
            return self.validate_request_or_return(request, ephemeral_turn);
        };

        let clean_summary = checkpoint_message
            .content
            .strip_prefix("<conversation-checkpoint>")
            .and_then(|text| text.strip_suffix("</conversation-checkpoint>"))
            .unwrap_or(&checkpoint_message.content)
            .trim()
            .to_string();
        let visual_summary = Message::assistant(self.session.id, clean_summary.clone());

        if let Some(persist) = &self.checkpoint_persister {
            let mut persisted_bundle = Vec::with_capacity(1 + candidate_messages.len());
            persisted_bundle.push(visual_summary.clone());
            persisted_bundle.extend(candidate_messages.clone());
            if let Err(error) = persist(&persisted_bundle) {
                self.compaction_diagnostic(format!(
                    "automatic compaction checkpoint was not activated because persistence failed: {error}"
                ));
                return self.validate_request_or_return(request, ephemeral_turn);
            }
        } else {
            self.compaction_diagnostic(
                "automatic compaction checkpoint was not activated because no durable persistence hook is configured".into(),
            );
            return self.validate_request_or_return(request, ephemeral_turn);
        }

        self.context_assembler = candidate_assembler;
        // candidate_request already contains this marker. Keep it in the
        // transcript/persistence snapshot for restart recovery, but do not
        // resend it on subsequent tool or assistant requests in this run.
        self.context_assembler.consume_compaction_continuation();
        self.record_transcript_only(visual_summary);
        self.record_transcript_only(checkpoint_message);
        self.record_transcript_only(continuation);
        let _ = self.event_bus.publish(SystemEvent::CompactionCompleted {
            session_id: self.session.id,
            original_message_count: result.original_message_count,
            compacted_message_count: result.compacted_message_count,
            tokens_before: current_tokens,
            tokens_after: candidate_tokens,
            summary: Some(clean_summary),
        });
        Ok(candidate_request)
    }

    fn validate_request_or_return(
        &mut self,
        request: CompletionRequest,
        ephemeral_turn: Option<(Message, usize)>,
    ) -> Result<CompletionRequest, AgentError> {
        if let Some((message, index)) = ephemeral_turn {
            self.context_assembler.insert_message(index, message);
        }
        self.context_assembler.validate_request(&request)?;
        // The current request owns a clone of any recovery marker. Removing
        // it from staged history makes that instruction one-shot in memory;
        // the durable transcript marker remains available after a restart.
        self.context_assembler.consume_compaction_continuation();
        Ok(request)
    }

    fn compaction_diagnostic(&mut self, message: String) {
        if self.compaction_diagnostic_reported {
            return;
        }
        self.compaction_diagnostic_reported = true;
        let _ = self.event_bus.publish(SystemEvent::ErrorOccurred {
            session_id: Some(self.session.id),
            message,
        });
    }

    fn record_transcript_only(&mut self, message: Message) {
        self.messages.push(message.clone());
        if let Some(observer) = &self.transcript_observer
            && let Ok(mut snapshot) = observer.write()
        {
            snapshot.push(message);
        }
    }
}

/// Some providers require at least one user or assistant message after system
/// instructions. A compacted checkpoint can consist only of system messages,
/// so add an ephemeral continuation turn to the request without polluting the
/// persisted transcript.
fn add_ephemeral_conversation_turn(
    request: &mut CompletionRequest,
    history: &[Message],
    session_id: mahcode_core::SessionId,
) -> Option<(Message, usize)> {
    let history_index = history
        .iter()
        .position(|message| message.role != mahcode_core::Role::System)
        .unwrap_or(history.len());
    if history
        .get(history_index)
        .is_some_and(|message| message.role == mahcode_core::Role::User)
    {
        return None;
    }

    let message = Message::user(session_id, EPHEMERAL_CONTINUATION);
    // `assemble_unchecked` prefixes the stored history with at most one
    // generated system instruction. Keep the synthetic turn at the exact
    // position it will occupy in the in-memory history.
    let history_offset = request.messages.len().saturating_sub(history.len());
    request.messages.insert(
        history_offset.saturating_add(history_index),
        message.clone(),
    );
    Some((message, history_index))
}
