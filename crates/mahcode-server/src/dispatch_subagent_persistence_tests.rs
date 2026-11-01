use super::*;

#[tokio::test]
async fn spawn_agent_persists_child_metadata_and_initial_task_before_completion() {
    let Fixture {
        mut state,
        bus,
        session_id,
        _temp_dir,
    } = fixture();
    let agent_dir = _temp_dir.path().join(".mc/agents");
    std::fs::create_dir_all(&agent_dir).expect("agent directory creates");
    std::fs::write(
        agent_dir.join("rust-coder.md"),
        "---\nname: rust-coder\ndescription: Writes Rust code\n---\nYou are a Rust coder.",
    )
    .expect("agent profile writes");

    let prompt = "Implement the requested change and report what you verified.";
    let provider = Arc::new(ScriptedProvider::new(vec![
        vec![
            StreamChunk::ToolCall(ToolCallDelta {
                index: 0,
                id: Some("call_spawn_agent".to_string()),
                name: Some("spawn_agent".to_string()),
                arguments_delta: format!(
                    r#"{{"agent":"rust-coder","task":{}}}"#,
                    serde_json::to_string(prompt).unwrap()
                ),
            }),
            StreamChunk::Done(None),
        ],
        vec![
            StreamChunk::Content("The requested change is complete.".to_string()),
            StreamChunk::Done(None),
        ],
        vec![
            StreamChunk::Content("The child task is complete.".to_string()),
            StreamChunk::Done(None),
        ],
    ]));
    state.provider = Some(provider);
    let mut rx = bus.subscribe();

    dispatch_turn(
        state.clone(),
        session_id,
        "Delegate this task to the Rust coder.".to_string(),
        None,
    )
    .await;

    let events = collect_events(&mut rx).await;
    let child_id = events
        .iter()
        .find_map(|event| match event {
            SystemEvent::SubagentSpawned {
                child_session_id, ..
            } => Some(*child_session_id),
            _ => None,
        })
        .expect("spawn event exposes the child session id");
    let child = state
        .db
        .get_session(&child_id)
        .expect("child lookup succeeds")
        .expect("spawn_agent child metadata persists");
    assert_eq!(child.parent_session_id, Some(session_id));
    assert_eq!(child.agent, "rust-coder");
    assert_eq!(child.status, SessionStatus::Completed);

    let messages = state
        .db
        .list_messages(&child_id)
        .expect("child transcript loads");
    assert_eq!(
        messages
            .iter()
            .filter(|message| message.role == Role::User)
            .count(),
        1
    );
    assert_eq!(messages[0].role, Role::User);
    assert_eq!(messages[0].content, prompt);
    assert!(messages.iter().any(|message| {
        message.role == Role::Assistant && message.content == "The requested change is complete."
    }));
}
