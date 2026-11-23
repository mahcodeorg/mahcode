use mahcode_core::ToolResult;
use mahcode_core::model::ImageAttachment;
use mahcode_core::tool::ToolContext;
use mahcode_core::{MessageId, SessionId};
use serde_json::json;

use super::save::{save_first_image, take_save_to, with_extension};

fn ctx(dir: &std::path::Path) -> ToolContext {
    ToolContext::new(SessionId::new(), MessageId::new(), dir.to_path_buf())
}

fn screenshot(data: &str) -> ToolResult {
    ToolResult {
        call_id: "c1".into(),
        output: "Screenshot of tab 1".into(),
        is_error: false,
        images: vec![ImageAttachment { media_type: "image/png".into(), data: data.into() }],
    }
}

#[test]
fn save_to_is_taken_out_of_the_params() {
    let mut params = json!({"action": "screenshot", "save_to": " shots/a.png "});
    assert_eq!(take_save_to(&mut params).as_deref(), Some("shots/a.png"));
    assert_eq!(params, json!({"action": "screenshot"}));

    let mut empty = json!({"action": "screenshot", "save_to": ""});
    assert_eq!(take_save_to(&mut empty), None);
    assert_eq!(empty, json!({"action": "screenshot"}));
    assert_eq!(take_save_to(&mut json!({"action": "screenshot"})), None);
}

#[test]
fn extension_follows_the_image_format_when_missing() {
    assert_eq!(with_extension("out/page", "image/jpeg"), "out/page.jpg");
    assert_eq!(with_extension("out/page", "image/png"), "out/page.png");
    assert_eq!(with_extension("out/page.webp", "image/png"), "out/page.webp");
}

#[tokio::test]
async fn image_is_written_inside_the_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let mut result = screenshot("aGVsbG8="); // "hello"
    save_first_image(&ctx(dir.path()), "c1", "browser_computer", json!({}), "out/shot", &mut result)
        .await
        .unwrap();
    let saved = dir.path().canonicalize().unwrap().join("out/shot.png");
    assert_eq!(std::fs::read(&saved).unwrap(), b"hello");
    assert!(result.output.starts_with("Screenshot of tab 1\nSaved screenshot to "), "{}", result.output);
    assert_eq!(result.images.len(), 1, "the model still gets the image");
}

#[tokio::test]
async fn result_without_image_saves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut result = screenshot("aGVsbG8=");
    result.images.clear();
    save_first_image(&ctx(dir.path()), "c1", "browser_computer", json!({}), "shot.png", &mut result)
        .await
        .unwrap();
    assert!(!dir.path().join("shot.png").exists());
    assert!(result.output.contains("nothing saved"), "{}", result.output);
}

#[tokio::test]
async fn invalid_base64_is_reported_not_written() {
    let dir = tempfile::tempdir().unwrap();
    let mut result = screenshot("@@not base64@@");
    save_first_image(&ctx(dir.path()), "c1", "browser_computer", json!({}), "shot.png", &mut result)
        .await
        .unwrap();
    assert!(!dir.path().join("shot.png").exists());
    assert!(result.output.contains("not valid base64"), "{}", result.output);
}

#[tokio::test]
async fn outside_the_workspace_without_permission_keeps_the_image() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let target = outside.path().join("shot.png");
    let mut result = screenshot("aGVsbG8=");
    save_first_image(&ctx(dir.path()), "c1", "browser_computer", json!({}), target.to_str().unwrap(), &mut result)
        .await
        .unwrap();
    assert!(!target.exists());
    assert!(result.output.contains("not saved to"), "{}", result.output);
    assert_eq!(result.images.len(), 1);
}
