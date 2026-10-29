use std::fs;

use mahcode_core::tool::{AsyncTool, ToolContext};
use mahcode_core::{MessageId, SessionId};
use serde_json::json;
use tempfile::tempdir;

use super::AgentTool;

fn context() -> ToolContext {
    ToolContext::new(
        SessionId::new(),
        MessageId::new(),
        std::path::PathBuf::new(),
    )
}

#[tokio::test]
async fn list_filters_profile_metadata_without_exposing_prompt_bodies() {
    let workspace = tempdir().unwrap();
    let agents = workspace.path().join(".mc/agents");
    fs::create_dir_all(&agents).unwrap();
    fs::write(
        agents.join("reviewer.md"),
        "---\nname: local-needle-reviewer\ndescription: Reviews changed code.\n---\nSECRET PROMPT BODY",
    )
    .unwrap();
    let tool = AgentTool::new(workspace.path(), None);
    let result = tool
        .execute(&context(), "search", json!({"query":"local-needle"}))
        .await
        .unwrap();
    let data: serde_json::Value = serde_json::from_str(&result.output).unwrap();
    assert_eq!(data["total_matches"], 1);
    assert_eq!(data["agents"][0]["name"], "local-needle-reviewer");
    assert_eq!(data["agents"][0]["format"], "md");
    assert!(
        data["agents"][0]["path"]
            .as_str()
            .unwrap()
            .ends_with("reviewer.md")
    );
    assert!(!result.output.contains("SECRET PROMPT BODY"));
}

#[tokio::test]
async fn list_refreshes_after_a_profile_is_created() {
    let workspace = tempdir().unwrap();
    let tool = AgentTool::new(workspace.path(), None);
    fs::create_dir_all(workspace.path().join(".mc/agents")).unwrap();
    fs::write(
        workspace.path().join(".mc/agents/new-agent.md"),
        "---\nname: new-agent\ndescription: Created during this session.\n---\nInstructions",
    )
    .unwrap();
    let result = tool
        .execute(&context(), "refresh", json!({}))
        .await
        .unwrap();
    assert!(result.output.contains("new-agent"));
}

#[tokio::test]
async fn list_fuzzy_matches_typo_and_search_ranks_are_stable() {
    let workspace = tempdir().unwrap();
    let agents = workspace.path().join(".mc/agents");
    fs::create_dir_all(&agents).unwrap();
    fs::write(
        agents.join("reviewer.md"),
        "---\nname: reviewer\ndescription: Reviews changes.\n---\nPrompt",
    )
    .unwrap();
    let tool = AgentTool::new(workspace.path(), None);
    let result = tool
        .execute(&context(), "fuzzy", json!({"query":"revwer"}))
        .await
        .unwrap();
    let data: serde_json::Value = serde_json::from_str(&result.output).unwrap();
    assert!(
        data["agents"]
            .as_array()
            .unwrap()
            .iter()
            .any(|agent| agent["name"] == "reviewer")
    );
    assert_eq!(
        super::agent_match_rank("reviewer", "", "reviewer"),
        Some((0, 0))
    );
    assert_eq!(
        super::agent_match_rank("code-reviewer", "", "reviewer"),
        Some((1, 0))
    );
    assert_eq!(
        super::agent_match_rank("reviewer", "", "revwer"),
        Some((2, 2))
    );
}

#[test]
fn fuzzy_match_can_correct_typo_in_compound_agent_name() {
    assert_eq!(
        super::agent_match_rank("code-reviewer", "", "code-revewer"),
        Some((2, 1))
    );
}
