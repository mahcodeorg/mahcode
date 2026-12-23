//! End-to-end checks that already-summarized knowledge survives combine,
//! compaction, handoff and engine migration. No live model calls.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use futures_util::stream;
use mahcode_agent::summary_request::SUMMARY_MAX_OUTPUT_TOKENS;
use mahcode_agent::system_prompts::SHARED_SUMMARY_RULES;
use mahcode_core::{Message, Session, SessionId, SessionStatus};
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk,
};
use uuid::Uuid;

use crate::bot_compactor::compact_session;
use crate::combine_runner::{LlmCombineSummarizer, run_combine_job_with_backoff};
use crate::combine_state::CancelToken;
use crate::db::ProjectRecord;
use crate::db_bots::{BotCheckpointRecord, BotRecord};
use crate::db_combine::{CombineJobWithItems, NewCombineJob, NewCombineJobItem};
use crate::dispatch_handoff::handoff_session;
use crate::engine_migration::{MIGRATION_MAX_CHARS, portable_context};
use crate::reflection::collect_llm;
use crate::routes::AppState;
use crate::{Database, TranscriptManager};

type Reply = Box<dyn Fn(&CompletionRequest) -> String + Send + Sync>;

struct Scripted {
    requests: Mutex<Vec<CompletionRequest>>,
    reply: Mutex<Reply>,
}

impl Scripted {
    fn set(&self, reply: impl Fn(&CompletionRequest) -> String + Send + Sync + 'static) {
        *self.reply.lock().unwrap() = Box::new(reply);
        self.requests.lock().unwrap().clear();
    }

    /// Requests whose system prompt contains `marker`.
    fn matching(&self, marker: &str) -> Vec<CompletionRequest> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.messages[0].content.contains(marker))
            .cloned()
            .collect()
    }

    fn assert_rules_everywhere(&self) {
        let requests = self.requests.lock().unwrap();
        assert!(!requests.is_empty());
        for request in requests.iter() {
            assert!(
                request.messages[0].content.contains(SHARED_SUMMARY_RULES),
                "rules missing: {}",
                request.messages[0].content
            );
        }
    }
}

#[async_trait]
impl LlmProvider for Scripted {
    fn provider_name(&self) -> &'static str {
        "scripted-preservation"
    }

    async fn stream(&self, request: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        self.requests.lock().unwrap().push(request.clone());
        let reply = (self.reply.lock().unwrap())(request);
        let reason = reply.starts_with(CUT).then(|| "max_tokens".to_string());
        Ok(Box::pin(stream::iter(vec![
            Ok(StreamChunk::Content(reply)),
            Ok(StreamChunk::Done(reason)),
        ])))
    }
}

struct Fixture {
    state: AppState,
    provider: Arc<Scripted>,
    project: String,
    dir: tempfile::TempDir,
}

const SYNTH: &str = "cross-referencing";
/// A reply starting with this is reported as stopped at the length limit.
const CUT: &str = "CUT";
const SUMMARIZE: &str = "summarizing one past coding session";

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let project = ProjectRecord {
        id: "proj-1".into(),
        path: dir.path().to_string_lossy().into_owned(),
        name: "demo".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let provider = Arc::new(Scripted {
        requests: Mutex::default(),
        reply: Mutex::new(Box::new(|_| "ok".to_string())),
    });
    let mut models = BTreeMap::new();
    models.insert(
        "wirellm/main".into(),
        crate::routes::ConfiguredModel {
            name: Some("Main".into()),
            context_window_tokens: None,
            vision: None,
        },
    );
    let state = AppState {
        db,
        transcript_mgr: Arc::new(TranscriptManager::new(dir.path().join(".transcripts"))),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: Some(provider.clone()),
        wirellm_url: None,
        wirellm_key: None,
        models,
        discovered_models: Arc::default(),
        default_model: Some("wirellm/main".into()),
        max_provider_retries: 0,
        event_bus: Default::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    Fixture {
        state,
        provider,
        project: project.id,
        dir,
    }
}

impl Fixture {
    fn session(&self, title: &str, turns: &[(&str, &str)]) -> SessionId {
        let mut s = Session::new("coder", &self.project, None);
        s.status = SessionStatus::Idle;
        s.title = Some(title.to_string());
        self.state.db.insert_session(&s).unwrap();
        for (user, assistant) in turns {
            self.say(s.id, user, assistant);
        }
        s.id
    }

    fn say(&self, sid: SessionId, user: &str, assistant: &str) {
        self.state
            .db
            .insert_message(&Message::user(sid, user))
            .unwrap();
        self.state
            .db
            .insert_message(&Message::assistant(sid, assistant))
            .unwrap();
    }

    async fn combine(&self, sources: &[SessionId]) -> CombineJobWithItems {
        let job_id = Uuid::new_v4().to_string();
        let items: Vec<_> = sources
            .iter()
            .enumerate()
            .map(|(position, id)| NewCombineJobItem {
                session_id: *id,
                position: position as i64,
                session_title: format!("Source {position}"),
                session_created_at: "2026-01-01T00:00:00Z".into(),
            })
            .collect();
        self.state
            .db
            .create_combine_job(
                &NewCombineJob {
                    id: job_id.clone(),
                    project_id: self.project.clone(),
                    workspace_id: None,
                    title: None,
                    model: Some("wirellm/main".into()),
                    delete_sources: true,
                    save_memory: false,
                },
                &items,
            )
            .unwrap();
        run_combine_job_with_backoff(
            self.state.clone(),
            job_id,
            Arc::new(LlmCombineSummarizer),
            CancelToken::new(),
            Duration::ZERO,
        )
        .await
        .unwrap()
        .unwrap()
    }

    fn exists(&self, id: SessionId) -> bool {
        self.state.db.get_session(&id).unwrap().is_some()
    }

    /// A session compacted by the split-tail compactor: old turns, a tail, and
    /// a `bot_checkpoints` row holding `summary`.
    fn compacted_session(&self, summary: &str) -> SessionId {
        let sid = self.session("Compacted", &[("ancient question", "ancient answer")]);
        let tail = Message::user(sid, "kept question");
        self.state.db.insert_message(&tail).unwrap();
        self.state
            .db
            .insert_message(&Message::assistant(sid, "kept answer"))
            .unwrap();
        let divider = Message::system(sid, "[mahcode:bot-checkpoint] compacted");
        self.state.db.insert_message(&divider).unwrap();
        self.state
            .db
            .insert_bot_checkpoint(&BotCheckpointRecord {
                id: Uuid::new_v4().to_string(),
                bot_id: None,
                session_id: sid,
                summary: summary.into(),
                tail_start_message_id: Some(tail.id.to_string()),
                divider_message_id: Some(divider.id.to_string()),
                compactor_model: "wirellm/main".into(),
                context_tokens_before: None,
                pending_external_seed: false,
                created_at: Utc::now().timestamp_millis(),
            })
            .unwrap();
        sid
    }

    fn turns_after_checkpoint(&self, sid: SessionId) {
        for i in 0..8 {
            self.say(sid, &format!("question {i}"), &format!("answer {i}"));
        }
    }

    fn latest_checkpoint(&self, sid: SessionId) -> String {
        self.state
            .db
            .latest_bot_checkpoint(&sid)
            .unwrap()
            .unwrap()
            .summary
    }
}

fn facts(count: usize) -> String {
    (0..count)
        .map(|i| format!("- changed crates/demo/src/module_{i}.rs"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn briefing() -> String {
    format!(
        "{}\n- MARKER-NEAR-THE-END\n\n**Source Sessions Index**\n- Auth work (2025-11-01)\n- Billing (2025-11-02)",
        facts(600)
    )
}

#[tokio::test]
async fn recombining_keeps_the_whole_briefing_and_its_source_index() {
    let fx = fixture();
    let a = fx.session("A", &[("build auth", "built auth")]);
    let b = fx.session("B", &[("build billing", "built billing")]);
    fx.provider.set(|r| {
        if r.messages[0].content.contains(SYNTH) {
            briefing()
        } else {
            "summary".into()
        }
    });
    let first = fx.combine(&[a, b]).await.job.target_session_id.unwrap();
    fx.provider.assert_rules_everywhere();
    assert!(briefing().len() > 20_000);

    // The model keeps the facts but forgets the old index, twice in a row.
    let mut previous = first;
    for round in 0..2 {
        let other = fx.session("C", &[("more", "did more")]);
        fx.provider.set(|r| {
            if r.messages[0].content.contains(SYNTH) {
                format!(
                    "{}\n\n**Source Sessions Index**\n- Source 1 (2026-01-01)",
                    facts(600)
                )
            } else {
                "summary".into()
            }
        });
        let done = fx.combine(&[previous, other]).await;
        let target = done.job.target_session_id.unwrap();

        // Only the raw session needed a summary; the briefing went through whole.
        assert_eq!(fx.provider.matching(SUMMARIZE).len(), 1, "round {round}");
        let synth = fx.provider.matching(SYNTH);
        assert_eq!(synth.len(), 1);
        if round == 0 {
            assert!(synth[0].messages[1].content.contains("MARKER-NEAR-THE-END"));
            assert!(synth[0].messages[1].content.contains(&facts(600)));
        }
        let text = fx.state.db.list_messages(&target).unwrap()[1]
            .content
            .clone();
        assert!(text.contains("Auth work (2025-11-01)"), "round {round}");
        assert!(text.contains("Billing (2025-11-02)"), "round {round}");
        assert!(
            !fx.exists(previous),
            "nothing was lost, so sources are deleted"
        );
        previous = target;
    }
}

#[tokio::test]
async fn later_turns_are_summarized_and_appended_to_the_verbatim_briefing() {
    let fx = fixture();
    let combined = fx.session(
        "Old combined",
        &[(
            "Combined Collective Knowledge briefing from 2 sessions:",
            &briefing(),
        )],
    );
    fx.say(combined, "add retries", "added retries");
    let compacted = fx.compacted_session("CHECKPOINT-MARKER");
    fx.provider.set(|r| {
        if r.messages[0].content.contains(SYNTH) {
            briefing()
        } else {
            "LATER-SUMMARY".into()
        }
    });
    fx.combine(&[combined, compacted]).await;

    let summaries = fx.provider.matching(SUMMARIZE);
    assert_eq!(summaries.len(), 2);
    assert!(
        summaries
            .iter()
            .all(|r| !r.messages[1].content.contains("MARKER-NEAR"))
    );
    assert!(
        summaries
            .iter()
            .all(|r| !r.messages[1].content.contains("ancient answer"))
    );
    let input = fx.provider.matching(SYNTH)[0].messages[1].content.clone();
    assert!(input.contains(&facts(600)));
    assert!(input.contains("CHECKPOINT-MARKER"));
    assert!(input.contains("Later in this session:\n\nLATER-SUMMARY"));
}

#[tokio::test]
async fn a_lossy_combine_is_retried_then_archives_its_sources() {
    let fx = fixture();
    let combined = fx.session(
        "Old combined",
        &[(
            "Combined Collective Knowledge briefing from 2 sessions:",
            &briefing(),
        )],
    );
    let other = fx.session("Other", &[("x", "y")]);
    fx.provider.set(|_| "tiny".into());
    let done = fx.combine(&[combined, other]).await;

    let synth = fx.provider.matching(SYNTH);
    assert_eq!(synth.len(), 2);
    assert!(synth[1].messages[1].content.contains("lost information"));
    for id in [combined, other] {
        let record = fx.state.db.get_session(&id).unwrap().expect("kept");
        assert!(record.archived_at.is_some());
    }
    assert!(
        done.job
            .error
            .unwrap()
            .contains("archived instead of deleted")
    );
    let target = done.job.target_session_id.unwrap();
    let seed = fx.state.db.list_messages(&target).unwrap()[0]
        .content
        .clone();
    assert!(seed.contains("archived instead of deleted"), "{seed}");
}

fn insert_bot(fx: &Fixture, sid: SessionId, prompt: &str) {
    let now = Utc::now().timestamp_millis();
    fx.state
        .db
        .insert_bot(&BotRecord {
            id: "bot-1".into(),
            project_id: fx.project.clone(),
            session_id: sid,
            name: "Ops".into(),
            description: String::new(),
            icon: "bot".into(),
            color: "purple".into(),
            instructions: String::new(),
            compactor_model: None,
            compactor_prompt: Some(prompt.into()),
            auto_compact_tokens: None,
            auto_compact_on_idle: false,
            keep_recent_turns: 2,
            context_enabled: false,
            created_at: now,
            updated_at: now,
        })
        .unwrap();
}

#[tokio::test]
async fn split_tail_compaction_retries_then_keeps_the_previous_checkpoint() {
    for custom in [false, true] {
        let fx = fixture();
        let sid = fx.compacted_session(&facts(100));
        if custom {
            insert_bot(&fx, sid, "Custom compaction prompt");
        }
        fx.turns_after_checkpoint(sid);
        fx.provider.set(|_| "tiny".into());
        compact_session(&fx.state, sid, None).await.unwrap();

        fx.provider.assert_rules_everywhere();
        let requests = fx.provider.requests.lock().unwrap().clone();
        assert_eq!(requests.len(), 2);
        assert_eq!(
            requests[0].messages[0]
                .content
                .starts_with("Custom compaction prompt"),
            custom
        );
        assert!(requests[1].messages[1].content.contains("module_99.rs"));
        let checkpoint = fx.latest_checkpoint(sid);
        assert!(checkpoint.starts_with("tiny"));
        assert!(checkpoint.contains("module_0.rs") && checkpoint.contains("module_99.rs"));
    }
}

#[tokio::test]
async fn handoff_and_migration_of_a_compacted_session_include_its_checkpoint() {
    let fx = fixture();
    let sid = fx.compacted_session("CHECKPOINT-MARKER in src/auth.rs");

    let migrated = portable_context(&fx.state, sid, "next", MIGRATION_MAX_CHARS).unwrap();
    assert!(
        migrated
            .text
            .contains("[Earlier conversation summary]\nCHECKPOINT-MARKER")
    );
    assert!(migrated.text.contains("kept answer"));
    assert!(!migrated.text.contains("ancient answer"));

    for custom in [false, true] {
        if custom {
            std::fs::create_dir_all(fx.dir.path().join(".mc")).unwrap();
            std::fs::write(fx.dir.path().join(".mc/handoff.md"), "Custom handoff").unwrap();
        }
        fx.provider.set(|_| "handoff".into());
        handoff_session(&fx.state, sid, None, false, false)
            .await
            .unwrap();
        fx.provider.assert_rules_everywhere();
        let request = fx.provider.requests.lock().unwrap()[0].clone();
        assert_eq!(
            request.messages[0].content.starts_with("Custom handoff"),
            custom
        );
        let all: String = request
            .messages
            .iter()
            .map(|m| m.content.as_str())
            .collect();
        assert!(all.contains("CHECKPOINT-MARKER"));
        assert!(!all.contains("ancient answer"));
    }
}

#[tokio::test]
async fn migration_carries_a_briefing_that_would_fall_off_the_replay() {
    let fx = fixture();
    let sid = fx.session(
        "Combined",
        &[(
            "Combined Collective Knowledge briefing from 2 sessions:",
            "BRIEFING-MARKER",
        )],
    );
    fx.say(sid, "go", &"z".repeat(1_500));
    fx.say(sid, "again", "recent reply");
    let migrated = portable_context(&fx.state, sid, "next", 1_000).unwrap();
    assert!(
        migrated
            .text
            .contains("[Earlier conversation summary]\nBRIEFING-MARKER")
    );
    assert!(migrated.text.contains("recent reply"));
}

fn paths(prefix: &str, count: usize) -> String {
    (0..count)
        .map(|i| format!("- {prefix}/file_{i}.rs"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn assert_archived(fx: &Fixture, done: &CombineJobWithItems, sources: &[SessionId]) {
    for id in sources {
        let record = fx.state.db.get_session(id).unwrap().expect("kept");
        assert!(record.archived_at.is_some());
    }
    let error = done.job.error.as_deref().expect("warning");
    assert!(error.contains("archived instead of deleted"), "{error}");
}

#[tokio::test]
async fn a_small_briefing_dropped_beside_a_large_one_keeps_the_sources() {
    let fx = fixture();
    let seed = "Combined Collective Knowledge briefing from 2 sessions:";
    let big = fx.session("Big", &[(seed, &briefing())]);
    let small = fx.session("Small", &[(seed, &paths("src/small", 10))]);
    fx.provider.set(|_| briefing());
    let done = fx.combine(&[big, small]).await;

    let synth = fx.provider.matching(SYNTH);
    assert_eq!(synth.len(), 2);
    assert!(synth[1].messages[1].content.contains("src/small/file_9.rs"));
    assert_archived(&fx, &done, &[big, small]);
}

#[tokio::test]
async fn a_first_combine_that_loses_one_session_keeps_the_sources() {
    let fx = fixture();
    let a = fx.session("Alpha", &[("alpha work", "did alpha")]);
    let b = fx.session("Beta", &[("beta work", "did beta")]);
    fx.provider.set(|r| {
        let synthesis = r.messages[0].content.contains(SYNTH);
        if synthesis || r.messages[1].content.contains("alpha work") {
            paths("src/alpha", 5)
        } else {
            paths("src/beta", 5)
        }
    });
    let done = fx.combine(&[a, b]).await;

    assert_eq!(fx.provider.matching(SYNTH).len(), 2);
    assert_archived(&fx, &done, &[a, b]);
    let target = done.job.target_session_id.unwrap();
    let text = fx.state.db.list_messages(&target).unwrap()[1]
        .content
        .clone();
    assert!(text.contains("- Source 0 (2026-01-01)"), "{text}");
    assert!(text.contains("- Source 1 (2026-01-01)"), "{text}");
}

#[tokio::test]
async fn a_first_combine_may_shorten_prose_and_ignores_sessions_with_few_identifiers() {
    let fx = fixture();
    let a = fx.session("Alpha", &[("alpha work", "did alpha")]);
    let b = fx.session("Beta", &[("beta work", "did beta")]);
    fx.provider.set(|r| {
        if r.messages[0].content.contains(SYNTH) {
            paths("src/alpha", 5)
        } else if r.messages[1].content.contains("alpha work") {
            format!(
                "{}{}",
                "- repeated prose\n".repeat(400),
                paths("src/alpha", 5)
            )
        } else {
            paths("src/beta", 2)
        }
    });
    let done = fx.combine(&[a, b]).await;

    assert_eq!(done.job.error, None);
    assert!(!fx.exists(a) && !fx.exists(b));
    assert!(
        fx.provider
            .requests
            .lock()
            .unwrap()
            .iter()
            .all(|r| r.max_tokens == Some(SUMMARY_MAX_OUTPUT_TOKENS))
    );
}

/// Streams `chunks` with a pause before each.
struct Slow {
    pause: Duration,
    chunks: usize,
}

#[async_trait]
impl LlmProvider for Slow {
    fn provider_name(&self) -> &'static str {
        "slow"
    }

    async fn stream(&self, _: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        let pause = self.pause;
        Ok(Box::pin(stream::unfold(
            self.chunks,
            move |left| async move {
                if left == 0 {
                    return None;
                }
                tokio::time::sleep(pause).await;
                Some((Ok(StreamChunk::Content("x".into())), left - 1))
            },
        )))
    }
}

#[tokio::test]
async fn combine_calls_time_out_on_silence_not_on_total_length() {
    let request = || CompletionRequest::new("m", Vec::new());
    let steady = Slow {
        pause: Duration::from_millis(20),
        chunks: 20,
    };
    let idle = Some(Duration::from_millis(250));
    let (response, truncated) = collect_llm(&steady, request(), idle).await.unwrap();
    assert_eq!((response.text.len(), truncated), (20, false));

    let stalled = Slow {
        pause: Duration::from_secs(30),
        chunks: 1,
    };
    let error = collect_llm(&stalled, request(), idle).await.unwrap_err();
    assert!(error.to_string().contains("sent nothing"), "{error}");
}

#[tokio::test]
async fn truncated_output_is_never_accepted() {
    let fx = fixture();
    let a = fx.session("A", &[("one", "1")]);
    let b = fx.session("B", &[("two", "2")]);
    fx.provider.set(|r| {
        if r.messages[0].content.contains(SYNTH) {
            "CUT half a brief".into()
        } else {
            "summary".into()
        }
    });
    let paused = fx.combine(&[a, b]).await;
    assert!(paused.job.target_session_id.is_none());
    assert!(paused.job.error.unwrap().contains("output limit"));
    assert!(fx.exists(a) && fx.exists(b));

    let sid = fx.compacted_session("PREVIOUS");
    fx.turns_after_checkpoint(sid);
    fx.provider.set(|_| "CUT half a checkpoint".into());
    assert!(compact_session(&fx.state, sid, None).await.is_err());
    assert_eq!(fx.latest_checkpoint(sid), "PREVIOUS");
}
