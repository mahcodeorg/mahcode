//! Tool-result images reach every provider in its own wire format.

use mahcode_core::model::ImageAttachment;
use mahcode_core::{Message, SessionId, ToolCall};
use serde_json::{Value, json};

use crate::{
    AnthropicConfig, AnthropicProvider, ChatGptProvider, CompletionRequest, GeminiConfig,
    GeminiProvider, OpenAiConfig, OpenAiProvider,
};

fn screenshot_turn() -> Vec<Message> {
    let session = SessionId::new();
    let mut assistant = Message::assistant(session, "");
    assistant.tool_calls.push(ToolCall {
        id: "call_1".into(),
        name: "computer".into(),
        arguments: json!({"action": "screenshot"}),
    });
    let mut tool = Message::tool(session, "call_1", "Screenshot taken", false);
    tool.tool_results[0].images.push(ImageAttachment {
        media_type: "image/png".into(),
        data: "iVBOR".into(),
    });
    vec![Message::user(session, "look"), assistant, tool]
}

fn request(messages: Vec<Message>) -> CompletionRequest {
    CompletionRequest::new("model", messages)
}

#[test]
fn anthropic_puts_image_blocks_inside_tool_result() {
    let provider = AnthropicProvider::new(AnthropicConfig::new("k".to_string()));
    let body = provider.build_request_body(&request(screenshot_turn()));
    let result = &body["messages"][2]["content"][0];
    assert_eq!(result["type"], "tool_result");
    assert_eq!(result["content"][0], json!({"type": "text", "text": "Screenshot taken"}));
    assert_eq!(
        result["content"][1],
        json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "iVBOR"}})
    );
}

#[test]
fn anthropic_keeps_plain_string_content_without_images() {
    let provider = AnthropicProvider::new(AnthropicConfig::new("k".to_string()));
    let session = SessionId::new();
    let body = provider.build_request_body(&request(vec![Message::tool(session, "c", "ok", false)]));
    assert_eq!(body["messages"][0]["content"][0]["content"], "ok");
    // The output is carried once, not repeated as a text block.
    assert_eq!(body["messages"][0]["content"].as_array().map(Vec::len), Some(1));
}

#[test]
fn openai_follows_tool_messages_with_one_user_image_message() {
    let provider = OpenAiProvider::new(OpenAiConfig::new("k".to_string()));
    let body = provider.build_request_body(&request(screenshot_turn()));
    let messages = body["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 4);
    assert_eq!(messages[2]["role"], "tool");
    assert_eq!(messages[2]["content"], "Screenshot taken");
    assert_eq!(messages[3]["role"], "user");
    assert_eq!(messages[3]["content"][1]["image_url"]["url"], "data:image/png;base64,iVBOR");
}

#[test]
fn openai_image_message_waits_for_the_whole_tool_run() {
    let provider = OpenAiProvider::new(OpenAiConfig::new("k".to_string()));
    let mut messages = screenshot_turn();
    let session = messages[0].session_id;
    messages[1].tool_calls.push(ToolCall {
        id: "call_2".into(),
        name: "read_page".into(),
        arguments: json!({}),
    });
    messages.push(Message::tool(session, "call_2", "tree", false));
    let body = provider.build_request_body(&request(messages));
    let roles: Vec<&str> = body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, ["user", "assistant", "tool", "tool", "user"]);
}

#[test]
fn gemini_adds_inline_data_part() {
    let provider = GeminiProvider::new(GeminiConfig::new("k".to_string()));
    let body = provider.build_request_body(&request(screenshot_turn()));
    let parts = &body["contents"][2]["parts"];
    assert_eq!(parts[1], json!({"inlineData": {"mimeType": "image/png", "data": "iVBOR"}}));
}

#[test]
fn chatgpt_sends_images_as_input_image_after_outputs() {
    let body = ChatGptProvider::build_request_body(&request(screenshot_turn()));
    let input = body["input"].as_array().unwrap();
    let output_at = input
        .iter()
        .position(|item| item["type"] == "function_call_output")
        .unwrap();
    let images: &Value = &input[output_at + 1];
    assert_eq!(images["role"], "user");
    assert_eq!(images["content"][1]["type"], "input_image");
    assert_eq!(images["content"][1]["image_url"], "data:image/png;base64,iVBOR");
}

const NOTE: &str = "[1 image(s) omitted: model model has no image input. Rely on the text of this result; inspect a web page with browser_read_page / browser_find / browser_get_page_text.]";

fn text_only_request() -> CompletionRequest {
    let mut request = request(screenshot_turn());
    request.supports_images = false;
    request
}

/// The serialized body carries no image bytes and does carry the note.
fn assert_text_only(body: &Value) {
    let text = body.to_string();
    assert!(!text.contains("iVBOR"), "image bytes leaked: {text}");
    assert!(!text.contains("base64"), "image part leaked: {text}");
    assert!(!text.contains("inlineData"), "image part leaked: {text}");
    assert!(!text.contains("input_image"), "image part leaked: {text}");
    assert!(text.contains(NOTE), "note missing: {text}");
}

#[test]
fn anthropic_replaces_images_with_note_for_text_only_model() {
    let provider = AnthropicProvider::new(AnthropicConfig::new("k".to_string()));
    let body = provider.build_request_body(&text_only_request());
    assert_text_only(&body);
    assert_eq!(
        body["messages"][2]["content"][0]["content"],
        format!("Screenshot taken\n{NOTE}")
    );
}

#[test]
fn openai_replaces_images_with_note_for_text_only_model() {
    let provider = OpenAiProvider::new(OpenAiConfig::new("k".to_string()));
    let body = provider.build_request_body(&text_only_request());
    assert_text_only(&body);
    let messages = body["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[2]["content"], format!("Screenshot taken\n{NOTE}"));
}

#[test]
fn openai_attaches_no_user_image_files_for_text_only_model() {
    let dir = std::env::temp_dir().join(format!("mahcode-vision-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("shot.png");
    std::fs::write(&path, b"\x89PNG fake").unwrap();
    let session = SessionId::new();
    let mut req = request(vec![Message::user(session, format!("see {}", path.display()))]);
    req.text_files = crate::TextFiles::Anywhere;
    let provider = OpenAiProvider::new(OpenAiConfig::new("k".to_string()));
    assert!(provider.build_request_body(&req).to_string().contains("base64"));
    req.supports_images = false;
    assert!(!provider.build_request_body(&req).to_string().contains("base64"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn gemini_replaces_images_with_note_for_text_only_model() {
    let provider = GeminiProvider::new(GeminiConfig::new("k".to_string()));
    let body = provider.build_request_body(&text_only_request());
    assert_text_only(&body);
    assert_eq!(body["contents"][2]["parts"].as_array().unwrap().len(), 1);
}

#[test]
fn chatgpt_replaces_images_with_note_for_text_only_model() {
    let body = ChatGptProvider::build_request_body(&text_only_request());
    assert_text_only(&body);
    let input = body["input"].as_array().unwrap();
    assert!(input.iter().all(|item| item["role"] != "user" || item["content"] == "look"));
}

#[test]
fn vision_requests_keep_images_by_default() {
    assert!(request(screenshot_turn()).supports_images);
    let body = ChatGptProvider::build_request_body(&request(screenshot_turn()));
    assert!(body.to_string().contains("input_image"));
}
