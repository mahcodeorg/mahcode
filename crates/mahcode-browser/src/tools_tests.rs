use std::sync::Arc;

use serde_json::json;

use super::bridge::BrowserBridge;
use super::protocol::BrowserResult;
use super::tools::{RELAY_TOOLS, browser_tools, browser_tools_enabled, to_tool_result};

#[test]
fn tool_names_are_prefixed_and_unique() {
    let tools = browser_tools(Arc::new(BrowserBridge::new("/nonexistent".into())), Default::default());
    let mut names: Vec<String> = tools.iter().map(|t| t.name().to_owned()).collect();
    assert_eq!(names.len(), RELAY_TOOLS.len() + 2);
    assert!(names.iter().all(|n| n.starts_with("browser_")));
    names.sort();
    names.dedup();
    assert_eq!(names.len(), RELAY_TOOLS.len() + 2);
    for tool in &tools {
        assert_eq!(tool.parameters_schema()["type"], "object", "{}", tool.name());
    }
}

#[test]
fn extension_content_maps_to_text_and_images() {
    let result = to_tool_result(
        "c1",
        BrowserResult {
            content: vec![
                json!({"type": "text", "text": "Screenshot 1280x800"}),
                json!({"type": "image", "data": "iVBOR", "mimeType": "image/png"}),
            ],
            is_error: false,
        },
    );
    assert_eq!(result.call_id, "c1");
    assert_eq!(result.output, "Screenshot 1280x800");
    assert_eq!(result.images.len(), 1);
    assert_eq!(result.images[0].media_type, "image/png");
}

#[test]
fn tools_are_enabled_by_the_socket_directory() {
    let config = tempfile::tempdir().unwrap();
    assert!(!browser_tools_enabled(config.path()));
    std::fs::create_dir(config.path().join("browser")).unwrap();
    assert!(browser_tools_enabled(config.path()));
}

#[test]
fn disabled_tools_are_not_registered() {
    let settings = mahcode_core::BrowserSettings {
        disabled_tools: vec!["javascript_tool".into(), "browser_batch".into()],
        ..Default::default()
    };
    let policy = Arc::new(super::policy::BrowserPolicy::from_settings(&settings));
    let tools = browser_tools(Arc::new(BrowserBridge::new("/nonexistent".into())), policy);
    let names: Vec<&str> = tools.iter().map(|t| t.name()).collect();
    assert_eq!(names.len(), RELAY_TOOLS.len());
    assert!(!names.contains(&"browser_javascript"));
    assert!(!names.contains(&"browser_batch"));
    assert!(names.contains(&"browser_navigate"));
}

#[test]
fn tool_result_text_is_masked() {
    let result = to_tool_result(
        "c1",
        BrowserResult {
            content: vec![json!({"type": "text", "text": "localStorage token=abcdefgh1234"})],
            is_error: false,
        },
    );
    assert_eq!(result.output, "localStorage token=••••[sensitive]");
}
