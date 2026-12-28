//! A scripted model and a daemon state for Bot Context tests.
//!
//! The model reads directives out of the transcript it is given: a line
//! `FACT: <section> | <text>` becomes an `add` quoting that line, `FAKE:` the
//! same with a made-up quote, and `EDIT: <op> | <item alias> | <text>` an edit
//! of an existing item. The judge rejects edits mentioning `UNSUPPORTED`.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use mahcode_core::{Message, Role, Session, SessionId, SessionStatus, SystemEvent};
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::Semaphore;
use tokio::sync::broadcast::Receiver;

use crate::db_bots::{BotRecord, DEFAULT_AUTO_COMPACT_TOKENS};
use crate::routes::{AppState, ConfiguredModel};
use crate::{Database, ProjectRecord};

pub(crate) const PROJECT: &str = "auto-project";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Extract,
    Verify,
    Review,
    Summary,
    Turn,
}

#[derive(Debug)]
pub(crate) struct Model {
    pub requests: Mutex<Vec<(Kind, Vec<Message>)>>,
    /// The model named by each request.
    pub asked: Mutex<Vec<String>>,
    pub fail_extract: AtomicBool,
    pub fail_verify: AtomicBool,
    pub fail_summary: AtomicBool,
    pub fail_summary_with_context_error: AtomicBool,
    pub fail_summary_over_chars: AtomicUsize,
    pub fail_turn: AtomicBool,
    pub panic_extract: AtomicBool,
    /// Extraction fails when its transcript holds this text.
    pub fail_on: Mutex<Option<String>>,
    /// Extraction waits for one permit each time this is set.
    pub gate: Mutex<Option<Arc<Semaphore>>>,
    /// The compaction summary waits for one permit each time this is set.
    pub summary_gate: Mutex<Option<Arc<Semaphore>>>,
    /// Extraction reasons for this many 60 s steps before answering.
    pub slow_steps: AtomicUsize,
    pub extract_delay_ms: AtomicU64,
    /// Raw replies for the next extraction calls.
    pub raw_replies: Mutex<Vec<String>>,
    /// Replies for the next clean-up calls; none left means no changes.
    pub review_replies: Mutex<Vec<String>>,
    pub fail_review: AtomicBool,
}

fn directives(input: &str) -> Vec<Value> {
    let mut alias = String::new();
    let mut edits = Vec::new();
    let transcript = input.split_once("<transcript>").map_or("", |(_, t)| t);
    for line in transcript.lines() {
        if let Some(head) = line.strip_prefix("### ") {
            alias = head.split_whitespace().next().unwrap_or_default().into();
            continue;
        }
        let find = |tag: &str| {
            line.find(tag)
                .map(|at| (&line[at..], &line[at + tag.len()..]))
        };
        if let Some((quote, rest)) = find("FACT: ").or_else(|| find("FAKE: ")) {
            let Some((section, text)) = rest.split_once(" | ") else {
                continue;
            };
            let quote = if quote.starts_with("FAKE") {
                "nobody ever wrote this"
            } else {
                quote
            };
            edits.push(
                json!({"op":"add","section":section,"text":text,"quote":quote,"message":alias}),
            );
        }
        if let Some((quote, rest)) = find("EDIT: ") {
            let parts: Vec<&str> = rest.split(" | ").collect();
            let mut edit = json!({"op":parts[0],"item":parts[1],"quote":quote,"message":alias});
            if let Some(text) = parts.get(2) {
                edit["text"] = json!(text);
            }
            edits.push(edit);
        }
    }
    edits
}

#[async_trait]
impl LlmProvider for Model {
    fn provider_name(&self) -> &'static str {
        "mock-context"
    }

    async fn stream(&self, req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        let system = req.messages.first().map_or("", |m| m.content.as_str());
        let input = req
            .messages
            .last()
            .map_or("", |m| m.content.as_str())
            .to_string();
        let kind = if system.contains("short page of facts") {
            Kind::Extract
        } else if system.contains("tidy a page of facts") {
            Kind::Review
        } else if system.contains("check proposed edits") {
            Kind::Verify
        } else if input.contains("<older-transcript>") {
            Kind::Summary
        } else {
            Kind::Turn
        };
        self.requests
            .lock()
            .unwrap()
            .push((kind, req.messages.clone()));
        self.asked.lock().unwrap().push(req.model.clone());
        let down = |flag: &AtomicBool| {
            flag.load(Ordering::SeqCst)
                .then(|| ProviderError::Stream("scripted failure".into()))
        };
        let reply = match kind {
            Kind::Extract => {
                assert!(!self.panic_extract.load(Ordering::SeqCst), "scripted panic");
                let gate = self.gate.lock().unwrap().clone();
                if let Some(gate) = gate {
                    gate.acquire().await.expect("gate").forget();
                }
                let delay = self.extract_delay_ms.load(Ordering::SeqCst);
                if delay > 0 {
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
                if let Some(err) = down(&self.fail_extract) {
                    return Err(err);
                }
                if self
                    .fail_on
                    .lock()
                    .unwrap()
                    .as_ref()
                    .is_some_and(|m| input.contains(m))
                {
                    return Err(ProviderError::Stream("scripted chunk failure".into()));
                }
                let mut raw = self.raw_replies.lock().unwrap();
                if raw.is_empty() {
                    json!({ "edits": directives(&input) }).to_string()
                } else {
                    raw.remove(0)
                }
            }
            Kind::Review => {
                if let Some(err) = down(&self.fail_review) {
                    return Err(err);
                }
                let mut replies = self.review_replies.lock().unwrap();
                if replies.is_empty() {
                    json!({ "changes": [] }).to_string()
                } else {
                    replies.remove(0)
                }
            }
            Kind::Verify => {
                if let Some(err) = down(&self.fail_verify) {
                    return Err(err);
                }
                let supported: Vec<usize> = input
                    .split("\n\n")
                    .filter(|block| !block.trim().is_empty() && !block.contains("UNSUPPORTED"))
                    .filter_map(|block| block.trim().split('.').next()?.parse().ok())
                    .collect();
                format!("Sure:\n```json\n{}\n```", json!({ "supported": supported }))
            }
            Kind::Summary => {
                let gate = self.summary_gate.lock().unwrap().clone();
                if let Some(gate) = gate {
                    gate.acquire().await.expect("gate").forget();
                }
                let over_chars = self.fail_summary_over_chars.load(Ordering::SeqCst);
                if self.fail_summary_with_context_error.load(Ordering::SeqCst)
                    || (over_chars > 0 && input.chars().count() > over_chars)
                {
                    return Err(ProviderError::ApiError {
                        status: 400,
                        message: "This request exceeds the model's maximum context length. However, your messages resulted in about 53879 tokens. Please reduce the length of the messages or run compaction.".into(),
                    });
                }
                if let Some(err) = down(&self.fail_summary) {
                    return Err(err);
                }
                "### Active Goals & Current State\nShipping the release.".to_string()
            }
            Kind::Turn => {
                if let Some(err) = down(&self.fail_turn) {
                    return Err(err);
                }
                "Understood.".to_string()
            }
        };
        let done = [StreamChunk::Content(reply), StreamChunk::Done(None)].map(Ok);
        let steps = if kind == Kind::Extract {
            self.slow_steps.load(Ordering::SeqCst)
        } else {
            0
        };
        let stalls = futures_util::stream::unfold(0, move |n| async move {
            if n >= steps {
                return None;
            }
            tokio::time::sleep(Duration::from_secs(60)).await;
            Some((Ok(StreamChunk::Thinking("hmm ".into())), n + 1))
        });
        Ok(Box::pin(futures_util::StreamExt::chain(
            stalls,
            futures_util::stream::iter(done),
        )))
    }
}

pub(crate) struct Fixture {
    pub state: AppState,
    pub model: Arc<Model>,
    _dir: TempDir,
}

pub(crate) fn fixture() -> Fixture {
    let dir = TempDir::new().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    db.insert_project(&ProjectRecord {
        id: PROJECT.into(),
        path: dir.path().to_string_lossy().into_owned(),
        name: "auto".into(),
        created_at: Utc::now(),
    })
    .unwrap();
    let model = Arc::new(Model {
        requests: Mutex::default(),
        asked: Mutex::default(),
        fail_extract: false.into(),
        fail_verify: false.into(),
        fail_summary: false.into(),
        fail_summary_with_context_error: false.into(),
        fail_summary_over_chars: 0.into(),
        fail_turn: false.into(),
        panic_extract: false.into(),
        fail_on: Mutex::default(),
        gate: Mutex::default(),
        summary_gate: Mutex::default(),
        slow_steps: 0.into(),
        extract_delay_ms: 0.into(),
        raw_replies: Mutex::default(),
        review_replies: Mutex::default(),
        fail_review: false.into(),
    });
    let mut state = crate::automation_test_support::harness().state;
    state.db = db;
    // Scripted failures fail at once; retry tests raise this.
    state.max_provider_retries = 0;
    state.provider = Some(model.clone());
    state.models = BTreeMap::from([(
        "mock/model".into(),
        ConfiguredModel {
            name: None,
            context_window_tokens: None,
            vision: None,
        },
    )]);
    state.discovered_models = Arc::new(RwLock::new(BTreeMap::new()));
    state.default_model = Some("mock/model".into());
    Fixture {
        state,
        model,
        _dir: dir,
    }
}

impl Fixture {
    pub fn bot(&self, id: &str, context_enabled: bool) -> BotRecord {
        let sid = SessionId::new();
        let now = Utc::now();
        self.state
            .db
            .insert_session(&Session {
                id: sid,
                project_id: PROJECT.into(),
                parent_session_id: None,
                agent: "Code".into(),
                title: Some("Ops".into()),
                status: SessionStatus::Idle,
                messages: Vec::new(),
                created_at: now,
                updated_at: now,
            })
            .unwrap();
        let bot = BotRecord {
            id: id.into(),
            project_id: PROJECT.into(),
            session_id: sid,
            name: "Ops".into(),
            description: String::new(),
            icon: "bot".into(),
            color: "purple".into(),
            instructions: String::new(),
            compactor_model: None,
            compactor_prompt: None,
            auto_compact_tokens: Some(DEFAULT_AUTO_COMPACT_TOKENS),
            auto_compact_on_idle: false,
            keep_recent_turns: 1,
            context_enabled,
            quota_resume_enabled: false,
            kind: Default::default(),
            permissions: None,
            folder_created: false,
            created_at: now.timestamp_millis(),
            updated_at: now.timestamp_millis(),
        };
        self.state.db.insert_bot(&bot).unwrap();
        if context_enabled {
            self.mark_built(&bot);
        }
        bot
    }

    /// Finish the first reading of an empty history.
    fn mark_built(&self, bot: &BotRecord) {
        let meta = crate::db_bot_context::WriteMeta {
            actor: "bot",
            trigger: "idle",
            bookmark: None,
            note: false,
            undoes: None,
            completes_build: true,
            skip_budget_archive: false,
        };
        self.state
            .db
            .context_write(&bot.id, meta, |_| Ok(Vec::new()))
            .unwrap();
    }

    /// A bot whose history has not been read yet.
    pub fn unbuilt_bot(&self, id: &str) -> BotRecord {
        let bot = self.bot(id, false);
        self.state
            .db
            .update_bot(
                id,
                &crate::db_bots::BotPatch {
                    context_enabled: Some(true),
                    ..Default::default()
                },
            )
            .unwrap();
        BotRecord {
            context_enabled: true,
            ..bot
        }
    }

    /// One completed turn.
    pub fn turn(&self, bot: &BotRecord, user: &str, assistant: &str) {
        for message in [
            Message::user(bot.session_id, user),
            Message::assistant(bot.session_id, assistant),
        ] {
            self.state.db.insert_message(&message).unwrap();
        }
    }

    pub fn calls(&self, kind: Kind) -> Vec<Vec<Message>> {
        self.model
            .requests
            .lock()
            .unwrap()
            .iter()
            .filter(|(k, _)| *k == kind)
            .map(|(_, m)| m.clone())
            .collect()
    }

    pub fn texts(&self, bot: &BotRecord) -> Vec<String> {
        self.state
            .db
            .context_items(&bot.id)
            .unwrap()
            .into_iter()
            .map(|i| i.text)
            .collect()
    }

    /// Run a manual update to completion.
    pub async fn update(&self, bot: &BotRecord) {
        crate::bot_context_update::try_spawn_update(&self.state, &bot.id, "manual")
            .expect("no update running")
            .await
            .unwrap();
    }

    /// The native history a turn would send now.
    pub fn native(&self, bot: &BotRecord) -> Vec<(Role, String)> {
        let history =
            crate::dispatch::load_session_history(&self.state.db, &bot.session_id).unwrap();
        crate::bot_compactor::apply_bot_checkpoint_to_native_history(
            &self.state,
            bot.session_id,
            history,
        )
        .into_iter()
        .map(|m| (m.role, m.content))
        .collect()
    }
}

pub(crate) fn drain(events: &mut Receiver<SystemEvent>) -> Vec<SystemEvent> {
    std::iter::from_fn(|| events.try_recv().ok()).collect()
}

/// Wait until a matching event arrives, returning everything seen.
pub(crate) async fn wait_for(
    events: &mut Receiver<SystemEvent>,
    matches: impl Fn(&SystemEvent) -> bool,
) -> Vec<SystemEvent> {
    let mut seen = Vec::new();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(600), events.recv())
            .await
            .expect("event in time")
            .expect("bus open");
        let done = matches(&event);
        seen.push(event);
        if done {
            return seen;
        }
    }
}

pub(crate) fn finished(event: &SystemEvent) -> bool {
    matches!(event, SystemEvent::BotContextUpdateFinished { .. })
}
