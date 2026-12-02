use crate::db_memories::{MemoryKind, MemoryScope};
use crate::reflection::extract::{extract_json_object, parse_extract_response};

#[test]
fn parse_extract_response_handles_fences_garbage_and_malformed_items() {
    let raw = r#"Sure, here is the JSON:
```json
{
  "candidates": [
    {
      "scope": "global",
      "kind": "user_preference",
      "content": "Always run cargo clippy before committing.",
      "confidence": 1.4,
      "evidence": "user said: always run clippy"
    },
    {
      "scope": "invalid_scope",
      "kind": "tooling",
      "content": "Should be ignored"
    },
    {
      "scope": "project",
      "kind": "tooling",
      "content": "   "
    },
    {
      "scope": "project",
      "kind": "project_fact",
      "content": "Tests live in sibling *_tests.rs files.",
      "confidence": 0.85,
      "evidence": "AGENTS.md rule"
    }
  ]
}
```
Hope that helps!"#;

    let slice = extract_json_object(raw).expect("json slice");
    assert!(slice.starts_with('{') && slice.ends_with('}'));

    let parsed = parse_extract_response(raw);
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].scope, MemoryScope::Global);
    assert_eq!(parsed[0].kind, MemoryKind::UserPreference);
    assert_eq!(parsed[0].confidence, 1.0); // clamped
    assert_eq!(parsed[1].scope, MemoryScope::Project);
    assert_eq!(parsed[1].kind, MemoryKind::ProjectFact);
    assert_eq!(parsed[1].confidence, 0.85);
}

#[test]
fn parse_extract_response_returns_empty_on_non_json() {
    assert!(parse_extract_response("no json here").is_empty());
    assert!(parse_extract_response("{not valid json}").is_empty());
}
