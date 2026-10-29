//! Tests for centralized built-in system prompts.

use super::system_prompts::{
    ANONYMOUS_SUBAGENT_SYSTEM_PROMPT, COMPACT_OVERSEER_PROMPT, DEFAULT_COMPACTION_PROMPT,
    DEFAULT_OVERSEER_PROMPT, MANAGER_SYSTEM_PROMPT_TEMPLATE, MANUAL_COMPACTION_SYSTEM_PROMPT,
    ONSTOP_OVERSEER_PROMPT, SUBAGENT_RETURN_PROTOCOL, WATCHER_OVERSEER_PROMPT,
    manager_system_prompt, subagent_session_prompt, subagent_system_prompt,
};

#[test]
fn manager_prompt_guides_on_demand_skill_and_agent_discovery() {
    let prompt = manager_system_prompt();

    assert!(prompt.contains("search `skill` and load"));
    assert!(prompt.contains("search `agents`"));
    assert!(prompt.contains("discovered canonical name"));
    assert!(prompt.contains("non-empty `system_prompt`"));
    assert!(prompt.contains("Omit `model` to inherit"));
    assert!(!prompt.contains("Always pass your current model"));
    assert!(MANAGER_SYSTEM_PROMPT_TEMPLATE.contains("spawn_agent"));
}

#[test]
fn subagent_fallback_prompts_cover_named_and_anonymous_agents() {
    assert_eq!(
        subagent_system_prompt(Some("reviewer")),
        "You are `reviewer`, an autonomous subagent process spawned to complete a focused task. Use the available tools, verify your work, and return a clear, concise result."
    );
    assert_eq!(
        subagent_system_prompt(None),
        ANONYMOUS_SUBAGENT_SYSTEM_PROMPT
    );
}

#[test]
fn subagent_final_response_is_the_parent_return_value() {
    let prompt = subagent_session_prompt("Configured reviewer instructions.");

    assert!(prompt.starts_with("Configured reviewer instructions."));
    assert!(prompt.contains(SUBAGENT_RETURN_PROTOCOL));
    assert!(prompt.contains("there is no separate finish tool to call"));
    assert!(prompt.contains("Do not send intermediate reports to the parent."));
}

#[test]
fn built_in_prompt_catalog_contains_both_compaction_modes_and_overseers() {
    for prompt in [DEFAULT_COMPACTION_PROMPT, MANUAL_COMPACTION_SYSTEM_PROMPT] {
        assert!(prompt.contains("### Objective & Current Goal"));
    }

    for prompt in [
        WATCHER_OVERSEER_PROMPT,
        ONSTOP_OVERSEER_PROMPT,
        COMPACT_OVERSEER_PROMPT,
        DEFAULT_OVERSEER_PROMPT,
    ] {
        assert!(!prompt.trim().is_empty());
    }
}
