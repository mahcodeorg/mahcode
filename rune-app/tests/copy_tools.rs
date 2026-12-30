//! "Copy code", "Copy command" and "Copy output".

mod chat_support;

use chat_support::{Harness, PHONE, WIDE, agent, user};
use serde_json::{Value, json};

const CODE: &str = "```sh\nwater --plant basil\nwater --plant thyme\n```";

fn bash(result: Value) -> Value {
    json!([{"id": "c1", "tool_name": "bash", "arguments": {"command": "ls plants"},
            "result": result}])
}

fn chat(name: &str, size: (f32, f32), calls: Value) -> Harness {
    let mut h = Harness::open(
        name,
        json!([
            user("u1", "Water them."),
            agent("a1", "", None, calls),
            agent(
                "a2",
                &format!("Run this:\n\n{CODE}\n\nDone."),
                None,
                json!([])
            ),
        ]),
        size,
    );
    h.open_turns();
    h
}

#[test]
fn code_is_copied_without_its_language_and_last_line_break() {
    let mut h = chat("copy_code", WIDE, bash(json!("basil")));
    let right = |h: &Harness| h.rect("copy-code-a2-0").map(|r| (r[0] + r[2]).round());
    let before = right(&h);
    h.click("copy-code-a2-0");
    assert_eq!(right(&h), before, "the button left its corner");
    assert_eq!(
        h.copied().as_deref(),
        Some("water --plant basil\nwater --plant thyme")
    );
    assert_eq!(h.label("copy-code-a2-0"), "Copied");
}

#[test]
fn a_code_block_shows_its_button_on_hover_and_a_phone_always() {
    let wide = chat("copy_code_hover", WIDE, bash(json!("basil")));
    assert_eq!(wide.opacity("copy-code-a2-0"), 0.0);
    let phone = chat("copy_code_phone", PHONE, bash(json!("basil")));
    assert_eq!(phone.opacity("copy-code-a2-0"), 1.0);
}

#[test]
fn fences_in_a_list_and_a_quote_have_their_buttons_too() {
    let body = "- step\n\n  ```\n  in list\n  ```\n\n> ```\n> in quote\n> ```\n";
    let mut h = Harness::open(
        "copy_code_nested",
        json!([user("u1", "Show."), agent("a1", body, None, json!([]))]),
        PHONE,
    );
    h.click("copy-code-a1-0");
    assert_eq!(h.copied().as_deref(), Some("in list"));
    h.click("copy-code-a1-1");
    assert_eq!(h.copied().as_deref(), Some("in quote"));
}

#[test]
fn the_command_is_copied_from_the_line_without_opening_it() {
    let mut h = chat("copy_line", WIDE, bash(json!("basil")));
    h.click("copy-line-a1:c1");
    assert_eq!(h.copied().as_deref(), Some("ls plants"));
    assert!(
        h.rect("copy-out-a1:c1").is_none(),
        "the press opened the line"
    );
}

#[test]
fn an_open_call_copies_its_command_and_its_whole_output() {
    let long = (0..90).map(|i| format!("line {i}")).collect::<Vec<_>>();
    let mut h = chat("copy_out", PHONE, bash(json!(long.join("\n"))));
    h.click("line-a1:c1");
    h.click("copy-cmd-a1:c1");
    assert_eq!(h.copied().as_deref(), Some("ls plants"));
    h.click("copy-out-a1:c1");
    assert_eq!(h.copied(), Some(long.join("\n")));
    assert!(
        h.rect("copy-cmd-a1:c1").is_some(),
        "the press folded the line"
    );
}

#[test]
fn an_empty_result_is_copied_as_the_web_app_writes_it() {
    let mut h = chat("copy_empty", PHONE, bash(json!("")));
    h.click("line-a1:c1");
    h.click("copy-out-a1:c1");
    assert_eq!(h.copied().as_deref(), Some("(empty)"));
}

#[test]
fn a_call_without_a_result_has_no_output_button() {
    let mut h = chat("copy_noresult", PHONE, bash(Value::Null));
    h.click("line-a1:c1");
    assert!(h.rect("copy-cmd-a1:c1").is_some());
    assert!(h.rect("copy-out-a1:c1").is_none());
}

#[test]
fn other_calls_copy_their_arguments_as_json() {
    let calls = json!([{"id": "c1", "tool_name": "read", "arguments": {"path": "beds.txt"},
                        "result": "two beds"}]);
    let mut h = chat("copy_args", PHONE, calls);
    assert!(h.rect("copy-line-a1:c1").is_none(), "no command to copy");
    h.click("line-a1:c1");
    assert_eq!(h.label("copy-args-a1:c1"), "Copy read arguments");
    h.click("copy-args-a1:c1");
    assert_eq!(
        h.copied().as_deref(),
        Some("{\n  \"path\": \"beds.txt\"\n}")
    );
}
