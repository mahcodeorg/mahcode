//! The request prefix must stay byte-identical between trims.

use std::path::PathBuf;

use mahcode_core::{Message, Session, ToolCall, ToolDefinition};
use serde_json::json;

use crate::context::{
    ContextAssembler, ContextConfig, MAX_TOOL_HISTORY_BYTES, TOOL_OUTPUT_OMISSION_MARKER,
    TOOL_OUTPUT_TRUNCATION_MARKER,
};

fn session() -> Session {
    Session::new("test-agent", "test-project", None)
}

/// One model step: the assistant's calls followed by a result of each size.
fn step(session: &Session, number: usize, sizes: &[usize]) -> Vec<Message> {
    let ids: Vec<String> = (0..sizes.len())
        .map(|i| format!("call-{number}-{i}"))
        .collect();
    let mut assistant = Message::assistant(session.id, "");
    assistant.tool_calls = ids
        .iter()
        .map(|id| ToolCall {
            id: id.clone(),
            name: "read".into(),
            arguments: json!({ "step": number }),
        })
        .collect();
    let mut messages = vec![assistant];
    for (id, size) in ids.iter().zip(sizes) {
        messages.push(Message::tool(session.id, id, "x".repeat(*size), false));
    }
    messages
}

/// The serialized messages of the request assembled from `history`.
fn request(session: &Session, history: &[Message]) -> Vec<String> {
    let config = ContextConfig {
        system_prompt: Some("system".into()),
        instruction_files: vec![],
        workspace_root: PathBuf::from("."),
        max_context_tokens: usize::MAX,
        model: Some("model".into()),
        thinking: None,
        inference_session_id: None,
    };
    let mut request = ContextAssembler::new(config)
        .with_messages(history.to_vec())
        .assemble(session, &[])
        .unwrap();
    // The generated system message gets a fresh id and time on each assembly;
    // providers only send its text.
    let system = request.messages.remove(0);
    std::iter::once(system.content)
        .chain(
            request
                .messages
                .iter()
                .map(|m| serde_json::to_string(m).unwrap()),
        )
        .collect()
}

fn omitted(request: &[String]) -> usize {
    request
        .iter()
        .filter(|m| m.contains(TOOL_OUTPUT_OMISSION_MARKER))
        .count()
}

#[test]
fn long_chat_keeps_the_request_prefix_between_batch_trims() {
    let session = session();
    let mut history = vec![Message::user(session.id, "go")];
    let mut previous = request(&session, &history);
    let (mut boundaries, mut reused, mut sent) = (0, 0, 0);
    for number in 0..150 {
        history.extend(step(&session, number, &[4_000 + (number % 7) * 2_000]));
        let next = request(&session, &history);
        let same = previous
            .iter()
            .zip(&next)
            .take_while(|(a, b)| a == b)
            .count();
        reused += next[..same].iter().map(String::len).sum::<usize>();
        sent += next.iter().map(String::len).sum::<usize>();
        if same < previous.len() {
            boundaries += 1;
            assert!(
                omitted(&next) > omitted(&previous),
                "step {number} rewrote the prefix"
            );
        } else {
            assert_eq!(omitted(&next), omitted(&previous));
        }
        previous = next;
    }
    println!(
        "boundaries: {boundaries}, reused prefix: {:.1}%",
        reused as f64 * 100.0 / sent as f64
    );
    // About 1.5 MB of output, a trim for every further 128 KiB after 256 KiB.
    assert!((8..=11).contains(&boundaries), "{boundaries} boundaries");
    assert!(reused * 100 / sent >= 90);
}

#[test]
fn a_reloaded_history_gets_the_same_cut() {
    let session = session();
    let mut history = Vec::new();
    for number in 0..60 {
        history.extend(step(&session, number, &[9_000, 3_000]));
    }
    let live = request(&session, &history);
    let stored = serde_json::to_string(&history).unwrap();
    let reloaded: Vec<Message> = serde_json::from_str(&stored).unwrap();
    assert!(omitted(&live) > 0);
    assert_eq!(request(&session, &reloaded), live);

    // Compaction bounds a copy and the assembler bounds it again.
    let mut bounded = history.clone();
    ContextAssembler::bound_tool_history(&mut bounded);
    assert_eq!(request(&session, &bounded), live);
}

#[test]
fn a_single_huge_result_is_truncated_not_omitted() {
    let session = session();
    let mut history = step(&session, 0, &[4 * MAX_TOOL_HISTORY_BYTES]);
    ContextAssembler::bound_tool_history(&mut history);
    assert!(history[1].content.ends_with(TOOL_OUTPUT_TRUNCATION_MARKER));
    assert_eq!(history[1].content, history[1].tool_results[0].output);
}

#[test]
fn a_chat_without_tool_output_is_unchanged() {
    let session = session();
    let history = vec![
        Message::user(session.id, "x".repeat(2 * MAX_TOOL_HISTORY_BYTES)),
        Message::assistant(session.id, "ok"),
        Message::tool(session.id, "empty", "", false),
    ];
    let mut bounded = history.clone();
    ContextAssembler::bound_tool_history(&mut bounded);
    assert_eq!(bounded, history);
}

#[test]
fn the_step_that_just_ran_is_kept_over_older_output() {
    let session = session();
    let mut history = Vec::new();
    for number in 0..10 {
        history.extend(step(&session, number, &[20_000]));
    }
    // Over the low limit on its own, under the high one.
    history.extend(step(&session, 10, &[32_000; 6]));
    ContextAssembler::bound_tool_history(&mut history);
    let newest = &history[history.len() - 6..];
    assert!(newest.iter().all(|m| m.content.len() == 32_000));
    assert_eq!(history[1].content, TOOL_OUTPUT_OMISSION_MARKER);

    // Over the high limit on its own: the newest results of the step stay.
    history.extend(step(&session, 11, &[32_000; 10]));
    ContextAssembler::bound_tool_history(&mut history);
    let newest = &history[history.len() - 10..];
    assert!(
        newest[..2]
            .iter()
            .all(|m| m.content == TOOL_OUTPUT_OMISSION_MARKER)
    );
    assert!(newest[2..].iter().all(|m| m.content.len() == 32_000));
}

#[test]
fn tools_are_listed_in_the_same_order_whatever_order_they_arrive_in() {
    let tool = |name: &str| ToolDefinition {
        name: name.into(),
        description: String::new(),
        parameters: json!({}),
    };
    let names = |tools: &[ToolDefinition]| {
        let config = ContextConfig {
            system_prompt: None,
            instruction_files: vec![],
            workspace_root: PathBuf::from("."),
            max_context_tokens: usize::MAX,
            model: Some("model".into()),
            thinking: None,
            inference_session_id: None,
        };
        let request = ContextAssembler::new(config)
            .assemble(&session(), tools)
            .unwrap();
        request
            .tools
            .into_iter()
            .map(|t| t.name)
            .collect::<Vec<_>>()
    };
    let forward = [tool("edit"), tool("read"), tool("shell")];
    let backward = [tool("shell"), tool("read"), tool("edit")];
    assert_eq!(names(&forward), names(&backward));
}
