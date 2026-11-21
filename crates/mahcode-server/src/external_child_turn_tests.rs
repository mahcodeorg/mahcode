//! Tests for routing native children to external engines.

use super::*;

#[test]
fn only_engine_models_route_externally() {
    for model in ["codex/gpt-6-luna", "codex/gpt-6-luna#xhigh", "claude-code/sonnet", "antigravity/gemini-3-pro"] {
        assert!(is_external_child_model(model), "{model}");
    }
    for model in ["wirellm/main", "opencode-go/glm-5.3-flash", "anthropic/claude-opus-5-5"] {
        assert!(!is_external_child_model(model), "{model}");
    }
}
