//! Family heuristic and priority order for model image support.

use crate::vision::{default_vision_for_model, resolve_vision};

#[test]
fn known_vision_families_accept_images() {
    for id in [
        "claude-sonnet-4-5",
        "anthropic/claude-opus-4-1",
        "claude-code/opus",
        "claude-code/sonnet#high",
        "openrouter/anthropic/claude-3.7-sonnet",
        "openai/gpt-4o-mini",
        "gpt-4.1",
        "chatgpt/gpt-5.1-codex",
        "codex/gpt-5",
        "o3",
        "openai/o4-mini",
        "o1",
        "gemini/gemini-2.5-pro",
        "antigravity/gemini-3-pro",
        "x-ai/grok-4",
        "grok-2-vision-1212",
        "opencode/nemotron-3.5-super-vl-free",
    ] {
        assert!(default_vision_for_model(id), "{id} should accept images");
    }
}

#[test]
fn text_only_and_unknown_models_do_not() {
    for id in [
        "wirellm/main",
        "opencode-go/glm-5.3-flash#high",
        "opencode/deepseek-v4.1-flash-free",
        "openai/gpt-oss-120b",
        "o1-mini",
        "o3-mini",
        "grok-3",
        "LocalPC/qwen",
        "",
        "mock",
    ] {
        assert!(!default_vision_for_model(id), "{id} should not accept images");
    }
}

#[test]
fn override_beats_catalog_beats_heuristic() {
    assert!(!resolve_vision("claude-code/opus", Some(false), Some(true)));
    assert!(resolve_vision("wirellm/main", Some(true), Some(false)));
    assert!(!resolve_vision("claude-code/opus", None, Some(false)));
    assert!(resolve_vision("wirellm/main", None, Some(true)));
    assert!(resolve_vision("claude-code/opus", None, None));
    assert!(!resolve_vision("wirellm/main", None, None));
}
