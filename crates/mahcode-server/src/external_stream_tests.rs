use super::*;

const CONV: &str = "f81bedb5-692e-46bf-b4c7-ef9eb105670d";
const CHILD: &str = "b10fff4b-6432-4f89-8d2a-95a74d43b986";

#[test]
fn subagent_active_step_parses_children_without_ids() {
    let line = format!(
        r#"{{"event":"step_update","step_update":{{"conversation_id":"{CONV}","step_index":6,"state":"ACTIVE","step_type":"subagent","tool_name":"invoke_subagent","subagent_info":{{"subagents":[{{"type_name":"general","role":"Echo tester","initial_prompt":"Reply BANANA"}}]}}}}}}"#
    );
    let event = parse_external_stream_line(&line).expect("parses");
    assert_eq!(
        event,
        ExternalEngineEvent::SubagentStarted {
            step_index: 6,
            tool_name: "invoke_subagent".into(),
            children: vec![ExternalChild {
                conversation_id: None,
                role: Some("Echo tester".into()),
                type_name: Some("general".into()),
                prompt: Some("Reply BANANA".into()),
            }],
        }
    );
}

#[test]
fn subagent_done_step_carries_child_conversation_ids() {
    let line = format!(
        r#"{{"event":"step_update","step_update":{{"conversation_id":"{CONV}","step_index":6,"state":"DONE","step_type":"subagent","tool_name":"invoke_subagent","duration_seconds":0.07,"subagent_info":{{"subagents":[{{"type_name":"general","role":"Echo tester","initial_prompt":"Reply BANANA","conversation_id":"{CHILD}","log_uri":"file:///x","workspace_uris":["file:///w"]}}]}}}}}}"#
    );
    let Some(ExternalEngineEvent::SubagentLaunched { step_index, children, duration_seconds, .. }) =
        parse_external_stream_line(&line)
    else {
        panic!("expected SubagentLaunched");
    };
    assert_eq!(step_index, 6);
    assert_eq!(duration_seconds, Some(0.07));
    assert_eq!(children[0].conversation_id.as_deref(), Some(CHILD));
    assert_eq!(children[0].label(), "Echo tester");
}

#[test]
fn error_states_become_tool_failures() {
    let subagent = r#"{"event":"step_update","step_update":{"step_index":2,"state":"ERROR","step_type":"subagent","tool_name":"invoke_subagent","subagent_info":{"subagents":[]}}}"#;
    assert_eq!(
        parse_external_stream_line(subagent),
        Some(ExternalEngineEvent::ToolFailed {
            step_index: 2,
            tool_name: "invoke_subagent".into(),
            error: "Step failed".into(),
        })
    );
    let tool = r#"{"event":"step_update","step_update":{"step_index":4,"state":"ERROR","step_type":"tool","tool_name":"run_command","error":"exit 1"}}"#;
    assert_eq!(
        parse_external_stream_line(tool),
        Some(ExternalEngineEvent::ToolFailed {
            step_index: 4,
            tool_name: "run_command".into(),
            error: "exit 1".into(),
        })
    );
}

#[test]
fn tool_done_keeps_duration() {
    let line = r#"{"event":"step_update","step_update":{"step_index":4,"state":"DONE","step_type":"tool","tool_name":"define_subagent","duration_seconds":0.5,"tool_info":{"output":"ok"}}}"#;
    assert_eq!(
        parse_external_stream_line(line),
        Some(ExternalEngineEvent::ToolCompleted {
            step_index: 4,
            tool_name: "define_subagent".into(),
            output: "ok".into(),
            duration_seconds: Some(0.5),
            parameters: None,
        })
    );
}

#[test]
fn tool_done_captures_full_parameters() {
    let line = r#"{"event":"step_update","step_update":{"step_index":5,"state":"DONE","step_type":"tool","tool_name":"edit_file","duration_seconds":0.2,"tool_info":{"parameters":{"Path":"a.yaml","Target":"old","Replacement":"new"},"output":"ok"}}}"#;
    assert_eq!(
        parse_external_stream_line(line),
        Some(ExternalEngineEvent::ToolCompleted {
            step_index: 5,
            tool_name: "edit_file".into(),
            output: "ok".into(),
            duration_seconds: Some(0.2),
            parameters: Some(serde_json::json!({"Path": "a.yaml", "Target": "old", "Replacement": "new"})),
        })
    );
}

#[test]
fn system_message_done_is_reported() {
    let line = r#"{"event":"step_update","step_update":{"step_index":8,"state":"DONE","step_type":"system_message","duration_seconds":0.0007}}"#;
    assert_eq!(
        parse_external_stream_line(line),
        Some(ExternalEngineEvent::SystemMessage { step_index: 8 })
    );
    let user_input = r#"{"event":"step_update","step_update":{"step_index":0,"state":"DONE","step_type":"user_input"}}"#;
    assert_eq!(parse_external_stream_line(user_input), None);
}

#[test]
fn user_messages_are_encoded_per_engine() {
    let agy = encode_user_message(ExternalEngineKind::Antigravity, "hi \"there\"");
    assert!(agy.ends_with('\n'));
    let value: serde_json::Value = serde_json::from_str(agy.trim()).unwrap();
    assert_eq!(value["event"], "user");
    assert_eq!(value["message"]["role"], "user");
    assert_eq!(value["message"]["content"], "hi \"there\"");

    let claude = encode_user_message(ExternalEngineKind::ClaudeCode, "hi");
    let value: serde_json::Value = serde_json::from_str(claude.trim()).unwrap();
    assert_eq!(value["type"], "user");
    assert_eq!(value["message"]["content"], "hi");
}

#[test]
fn call_ids_are_namespaced_by_conversation() {
    assert_eq!(engine_call_id(ExternalEngineKind::Antigravity, CONV, 6), "agy-f81bedb5-6");
    assert_eq!(engine_call_id(ExternalEngineKind::Antigravity, CHILD, 6), "agy-b10fff4b-6");
    assert_eq!(engine_call_id(ExternalEngineKind::Antigravity, "", 3), "agy-3");
}

#[test]
fn interrupt_request_is_a_claude_control_request() {
    let line = crate::external_stream::encode_interrupt_request("mahcode-steer-1");
    assert!(line.ends_with('\n'));
    let value: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
    assert_eq!(value["type"], "control_request");
    assert_eq!(value["request_id"], "mahcode-steer-1");
    assert_eq!(value["request"]["subtype"], "interrupt");
}
