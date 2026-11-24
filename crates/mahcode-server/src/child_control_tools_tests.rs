use std::sync::Arc;

use async_trait::async_trait;
use futures_util::stream;
use mahcode_agent::context::{ContextAssembler, ContextConfig};
use mahcode_agent::{ChildControlRegistry, Message, RunnerConfig, SessionRunner};
use mahcode_core::tool::{AsyncTool, ToolContext};
use mahcode_core::{EventBus, MessageId, Session, SessionId, ToolDefinition};
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk,
};
use serde_json::json;
use tempfile::TempDir;

use crate::Database;
use crate::child_control_tools::{
    child_control_tools, child_control_tools_with_acknowledgment_timeout,
};
use crate::db::PendingSubagentResult;
use crate::db::ProjectRecord;

struct ImmediateProvider;

#[async_trait]
impl LlmProvider for ImmediateProvider {
    fn provider_name(&self) -> &'static str {
        "child-control-test"
    }

    async fn stream(&self, _request: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        Ok(Box::pin(stream::iter([
            Ok(StreamChunk::Content("child completed".into())),
            Ok(StreamChunk::Done(None)),
        ])))
    }
}

struct PendingProvider;

#[async_trait]
impl LlmProvider for PendingProvider {
    fn provider_name(&self) -> &'static str {
        "pending-child-control-test"
    }

    async fn stream(&self, _request: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        Ok(Box::pin(stream::pending::<
            Result<StreamChunk, ProviderError>,
        >()))
    }
}

fn runner(
    session: Session,
    history: Vec<Message>,
    event_bus: EventBus,
    provider: Arc<dyn LlmProvider>,
) -> SessionRunner {
    SessionRunner::new(
        session,
        provider,
        mahcode_core::tool::ToolRegistry::new(),
        event_bus,
        ContextAssembler::new(ContextConfig {
            system_prompt: Some("test".into()),
            instruction_files: Vec::new(),
            workspace_root: std::env::temp_dir(),
            max_context_tokens: usize::MAX,
            model: Some("wirellm/main".into()),
            thinking: None,
            inference_session_id: None,
        })
        .with_messages(history),
        RunnerConfig::default(),
    )
}

struct Fixture {
    _temp: TempDir,
    db: Arc<Database>,
    registry: ChildControlRegistry,
    parent: SessionId,
    child: SessionId,
}

fn fixture() -> Fixture {
    fixture_with_provider(Arc::new(ImmediateProvider))
}

fn fixture_with_provider(provider: Arc<dyn LlmProvider>) -> Fixture {
    let child_id = SessionId::new();
    let history = (0..25)
        .map(|index| Message::user(child_id, format!("prior {index}")))
        .collect();
    fixture_with_provider_and_history(provider, history)
}

fn fixture_with_provider_and_history(
    provider: Arc<dyn LlmProvider>,
    history: Vec<Message>,
) -> Fixture {
    let temp = TempDir::new().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let project = ProjectRecord {
        id: "child-control-project".into(),
        path: temp.path().to_string_lossy().into_owned(),
        name: "child-control-project".into(),
        created_at: chrono::Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let parent_session = Session::new("manager", &project.id, None);
    db.insert_session(&parent_session).unwrap();
    let child_session = Session::new("coder", &project.id, Some(parent_session.id));
    db.store_background_child_session_with_prompt(
        &child_session,
        Some("wirellm/main"),
        "initial child task",
    )
    .unwrap();
    let bus = EventBus::default();
    let runner = runner(child_session.clone(), history, bus, provider);
    let registry = ChildControlRegistry::new();
    registry
        .spawn(
            parent_session.id,
            child_session.id,
            runner,
            "initial child task".into(),
            None,
        )
        .unwrap();
    Fixture {
        _temp: temp,
        db,
        registry,
        parent: parent_session.id,
        child: child_session.id,
    }
}

#[tokio::test]
async fn inspection_caps_serialized_bytes_and_marks_truncated_fields() {
    let child_id = SessionId::new();
    let mut history = (0..120)
        .map(|index| Message::user(child_id, format!("message {index}: {}", "x".repeat(4_000))))
        .collect::<Vec<_>>();
    let mut oversized = Message::assistant(child_id, "content".repeat(20_000));
    oversized.thinking = Some("reasoning".repeat(20_000));
    oversized.tool_calls.push(mahcode_core::ToolCall {
        id: "large-call".into(),
        name: "shell".into(),
        arguments: json!({"command": "arg".repeat(20_000)}),
    });
    oversized.tool_results.push(mahcode_core::ToolResult {
        call_id: "large-call".into(),
        output: "result".repeat(20_000),
        is_error: false,
        images: Vec::new(),
    });
    history.push(oversized);

    let fixture = fixture_with_provider_and_history(Arc::new(ImmediateProvider), history);
    let tools = child_control_tools(fixture.registry.clone(), Arc::clone(&fixture.db));
    let inspected = tool(&tools, "inspect_latest_messages")
        .execute(
            &context(fixture.parent),
            "inspect",
            json!({"session_id":fixture.child.to_string(),"limit":100}),
        )
        .await
        .unwrap();

    assert!(inspected.output.len() <= 64 * 1024);
    let messages: Vec<serde_json::Value> =
        serde_json::from_str(&inspected.output).expect("bounded output remains valid JSON");
    assert_eq!(messages.len(), 100, "latest-N message count is preserved");
    assert!(
        messages[0]["content"]
            .as_str()
            .unwrap()
            .starts_with("message 21: ")
    );
    assert!(
        messages[1]["content"]
            .as_str()
            .unwrap()
            .starts_with("message 22: ")
    );
    assert!(
        messages.last().unwrap()["content"]
            .as_str()
            .unwrap()
            .starts_with("content")
    );
    let oversized_message = messages
        .iter()
        .find(|message| !message["tool_calls"].as_array().unwrap().is_empty())
        .expect("large tool invocation remains represented");
    assert!(
        oversized_message["content"]
            .as_str()
            .unwrap()
            .ends_with("[truncated]")
    );
    assert!(
        oversized_message["thinking"]
            .as_str()
            .unwrap()
            .ends_with("[truncated]")
    );
    assert!(
        oversized_message["tool_calls"][0]["arguments"]["command"]
            .as_str()
            .unwrap()
            .ends_with("[truncated]")
    );
    assert!(
        oversized_message["tool_results"][0]["output"]
            .as_str()
            .unwrap()
            .ends_with("[truncated]")
    );
    assert!(
        oversized_message["truncation"]["omitted_fields"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert!(
        oversized_message["truncation"]["omitted_text_chars"]
            .as_u64()
            .unwrap()
            > 0
    );
}

fn tool<'a>(tools: &'a [Arc<dyn AsyncTool>], name: &str) -> &'a Arc<dyn AsyncTool> {
    tools.iter().find(|tool| tool.name() == name).unwrap()
}

fn context(session_id: SessionId) -> ToolContext {
    ToolContext::new(session_id, MessageId::new(), std::env::temp_dir())
}

#[tokio::test]
async fn tools_authorize_descendants_from_context_and_inspection_defaults_to_twenty() {
    let fixture = fixture();
    let tools = child_control_tools(fixture.registry.clone(), Arc::clone(&fixture.db));
    let listing = tool(&tools, "child_sessions")
        .execute(&context(fixture.parent), "list", json!({}))
        .await
        .unwrap();
    let listed: serde_json::Value = serde_json::from_str(&listing.output).unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(listed[0]["session_id"], fixture.child.to_string());

    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            if fixture
                .registry
                .get_authorized(fixture.parent, fixture.child)
                .unwrap()
                .latest_run()
                .await
                .state
                == mahcode_agent::ChildRunState::Completed
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();

    let inspected = tool(&tools, "inspect_latest_messages")
        .execute(
            &context(fixture.parent),
            "inspect",
            json!({"session_id":fixture.child.to_string()}),
        )
        .await
        .unwrap();
    let messages: Vec<Message> = serde_json::from_str(&inspected.output).unwrap();
    assert_eq!(messages.len(), 20);
    assert_eq!(messages.last().unwrap().content, "child completed");

    let explicit_limit = tool(&tools, "inspect_latest_messages")
        .execute(
            &context(fixture.parent),
            "inspect",
            json!({"session_id":fixture.child.to_string(),"limit":3}),
        )
        .await
        .unwrap();
    let last_three: Vec<Message> = serde_json::from_str(&explicit_limit.output).unwrap();
    assert_eq!(last_three.len(), 3);

    let outsider = tool(&tools, "inspect_latest_messages")
        .execute(
            &context(SessionId::new()),
            "inspect",
            json!({"session_id":fixture.child.to_string()}),
        )
        .await;
    assert!(outsider.is_err());
    assert!(
        tool(&tools, "inspect_latest_messages")
            .execute(
                &context(fixture.parent),
                "inspect",
                json!({"session_id":fixture.child.to_string(),"limit":101}),
            )
            .await
            .is_err()
    );
}

#[tokio::test]
async fn cancel_and_resume_keep_session_and_persist_injected_message_before_ack() {
    let fixture = fixture_with_provider(Arc::new(PendingProvider));
    let tools = child_control_tools(fixture.registry.clone(), Arc::clone(&fixture.db));
    let handle = fixture
        .registry
        .get_authorized(fixture.parent, fixture.child)
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while handle.latest_run().await.state != mahcode_agent::ChildRunState::Running {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();

    let cancelled = tool(&tools, "cancel_child")
        .execute(
            &context(fixture.parent),
            "cancel",
            json!({"session_id":fixture.child.to_string()}),
        )
        .await
        .unwrap();
    let cancelled: serde_json::Value = serde_json::from_str(&cancelled.output).unwrap();
    assert_eq!(cancelled["accepted"], true);
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while handle.latest_run().await.state != mahcode_agent::ChildRunState::Stopped {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();

    let old_report = PendingSubagentResult {
        parent_session_id: fixture.parent,
        child_session_id: fixture.child,
        agent: "coder".into(),
        success: false,
        summary: "first generation failed".into(),
    };
    fixture
        .db
        .store_pending_subagent_result(&old_report)
        .unwrap();
    assert_eq!(
        fixture
            .db
            .deliver_pending_subagent_results(&fixture.parent)
            .unwrap(),
        1
    );

    let instruction = "resume the same child session";
    let resumed = tool(&tools, "resume_child")
        .execute(
            &context(fixture.parent),
            "resume",
            json!({"session_id":fixture.child.to_string(),"message":instruction}),
        )
        .await
        .unwrap();
    let resumed: serde_json::Value = serde_json::from_str(&resumed.output).unwrap();
    assert_eq!(resumed["accepted"], true);
    assert_eq!(resumed["status"], "applied");
    assert_eq!(resumed["session_id"], fixture.child.to_string());
    let message_id: MessageId = resumed["message_id"]
        .as_str()
        .unwrap()
        .parse()
        .expect("resume result includes the persisted message ID");

    let durable = fixture
        .db
        .list_messages(&fixture.child)
        .unwrap()
        .into_iter()
        .find(|message| message.content == instruction)
        .expect("resumed message is durably persisted");
    assert_eq!(durable.role, mahcode_core::Role::User);
    assert_eq!(durable.id, message_id);
    assert!(
        handle
            .transcript_snapshot()
            .unwrap()
            .iter()
            .any(|message| message.id == durable.id)
    );
    assert_eq!(handle.child_session_id(), fixture.child);
    assert_eq!(
        fixture
            .db
            .deliver_pending_subagent_results(&fixture.parent)
            .unwrap(),
        0,
        "resuming clears the previous generation's delivered result slot"
    );
    let new_report = PendingSubagentResult {
        success: true,
        summary: "resumed generation completed".into(),
        ..old_report
    };
    fixture
        .db
        .store_pending_subagent_result(&new_report)
        .unwrap();
    assert_eq!(
        fixture
            .db
            .deliver_pending_subagent_results(&fixture.parent)
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn queued_steer_timeout_returns_pending_with_accepted_message_id() {
    let fixture = fixture_with_provider(Arc::new(PendingProvider));
    let tools = child_control_tools_with_acknowledgment_timeout(
        fixture.registry.clone(),
        Arc::clone(&fixture.db),
        std::time::Duration::ZERO,
    );
    let handle = fixture
        .registry
        .get_authorized(fixture.parent, fixture.child)
        .unwrap();
    while handle.latest_run().await.state != mahcode_agent::ChildRunState::Running {
        tokio::task::yield_now().await;
    }

    let tool = Arc::clone(tool(&tools, "steer_child"));
    let parent = fixture.parent;
    let child_id = fixture.child;
    let content = "queued while provider is still streaming";
    let operation = tokio::spawn(async move {
        tool.execute(
            &context(parent),
            "steer",
            json!({"session_id":child_id.to_string(),"message":content}),
        )
        .await
        .unwrap()
    });

    let output = operation.await.unwrap();
    let result: serde_json::Value = serde_json::from_str(&output.output).unwrap();
    assert_eq!(result["accepted"], true);
    assert_eq!(result["status"], "pending");
    assert_eq!(result["session_id"], fixture.child.to_string());
    let message_id: MessageId = result["message_id"]
        .as_str()
        .unwrap()
        .parse()
        .expect("pending result includes a stable message ID");
    assert!(
        fixture
            .db
            .list_messages(&fixture.child)
            .unwrap()
            .iter()
            .all(|message| message.id != message_id),
        "a steer remains queued until the child reaches a safe boundary"
    );
}

#[tokio::test]
async fn resume_tool_rejects_a_child_that_already_completed() {
    let fixture = fixture();
    let tools = child_control_tools(fixture.registry.clone(), Arc::clone(&fixture.db));
    let handle = fixture
        .registry
        .get_authorized(fixture.parent, fixture.child)
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while handle.latest_run().await.state != mahcode_agent::ChildRunState::Completed {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();

    let instruction = "do not create a second completed report";
    let result = tool(&tools, "resume_child")
        .execute(
            &context(fixture.parent),
            "resume",
            json!({"session_id":fixture.child.to_string(),"message":instruction}),
        )
        .await
        .unwrap();
    let result: serde_json::Value = serde_json::from_str(&result.output).unwrap();
    assert_eq!(result["accepted"], false);
    assert_eq!(result["status"], "rejected");
    assert!(result["message_id"].as_str().is_some());
    assert!(
        !fixture
            .db
            .list_messages(&fixture.child)
            .unwrap()
            .iter()
            .any(|message| message.content == instruction)
    );
}

#[tokio::test]
async fn manager_tool_surface_has_no_caller_supplied_parent_identity() {
    let fixture = fixture();
    let tools = child_control_tools(fixture.registry, fixture.db);
    let definitions: Vec<ToolDefinition> = tools
        .iter()
        .map(|tool| ToolDefinition {
            name: tool.name().to_string(),
            description: tool.description().to_string(),
            parameters: tool.parameters_schema(),
        })
        .collect();
    for definition in definitions {
        assert!(definition.parameters["properties"]["parent_session_id"].is_null());
    }
}
