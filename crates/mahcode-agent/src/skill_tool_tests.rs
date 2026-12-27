use std::fs;

use mahcode_core::tool::{AsyncTool, ToolContext, ToolError};
use mahcode_core::{MessageId, SessionId};
use serde_json::json;
use tempfile::tempdir;

use crate::discovery::SkillRegistry;
use crate::skill_tool::SkillTool;

fn tool(root: &std::path::Path) -> SkillTool {
    SkillTool::new(SkillRegistry::discover(root))
}

fn context() -> ToolContext {
    ToolContext::new(
        SessionId::new(),
        MessageId::new(),
        std::path::PathBuf::new(),
    )
}

#[tokio::test]
async fn list_returns_skill_metadata_without_loading_instructions() {
    let workspace = tempdir().unwrap();
    let tool = tool(workspace.path());
    let result = tool
        .execute(
            &context(),
            "list-1",
            json!({"action":"list","query":"agent-authoring"}),
        )
        .await
        .unwrap();

    let catalog: serde_json::Value = serde_json::from_str(&result.output).unwrap();
    assert_eq!(catalog["total_matches"], 1);
    assert_eq!(catalog["skills"][0]["name"], "agent-authoring");
    assert_eq!(
        catalog["skills"][0]["path"],
        "bundled://mahcode/skills/agent-authoring"
    );
    assert!(!result.output.contains("Choose the right scope"));
}

#[tokio::test]
async fn load_returns_bundled_or_discovered_skill_body_on_demand() {
    let workspace = tempdir().unwrap();
    let skill_dir = workspace.path().join(".mc/skills/local-workflow");
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: local-workflow\ndescription: Local test workflow.\n---\nLocal instructions.",
    )
    .unwrap();
    let tool = tool(workspace.path());

    let built_in = tool
        .execute(
            &context(),
            "load-builtin",
            json!({"action":"load","name":"agent-authoring"}),
        )
        .await
        .unwrap();
    assert!(built_in.output.contains("Choose the right scope"));

    let local = tool
        .execute(
            &context(),
            "load-local",
            json!({"action":"load","name":"local-workflow"}),
        )
        .await
        .unwrap();
    assert!(local.output.contains("Local instructions."));
    assert!(
        local
            .output
            .replace('\\', "/")
            .contains(".mc/skills/local-workflow")
    );
}

#[tokio::test]
async fn skill_authoring_is_listed_and_loaded_as_an_independent_builtin() {
    let workspace = tempdir().unwrap();
    let tool = tool(workspace.path());
    let listed = tool
        .execute(
            &context(),
            "list-skill-authoring",
            json!({"action":"list","query":"skill-authoring"}),
        )
        .await
        .unwrap();
    let catalog: serde_json::Value = serde_json::from_str(&listed.output).unwrap();
    assert_eq!(catalog["total_matches"], 1);
    assert_eq!(catalog["skills"][0]["name"], "skill-authoring");
    assert_eq!(
        catalog["skills"][0]["path"],
        "bundled://mahcode/skills/skill-authoring"
    );

    let loaded = tool
        .execute(
            &context(),
            "load-skill-authoring",
            json!({"action":"load","name":"skill-authoring"}),
        )
        .await
        .unwrap();
    let instructions = loaded
        .output
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(instructions.contains("<project>/.mc/skills/<name>/SKILL.md"));
    assert!(
        instructions.contains("must exactly match the containing directory"),
        "loaded instructions: {instructions}"
    );
}

#[tokio::test]
async fn workspace_skill_tool_discovers_skills_created_after_tool_construction() {
    let workspace = tempdir().unwrap();
    let tool = SkillTool::for_workspace(workspace.path());
    let skill_dir = workspace.path().join(".mc/skills/late-skill");
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: late-skill\ndescription: Created during the session.\n---\nFresh instructions.",
    )
    .unwrap();

    let listed = tool
        .execute(
            &context(),
            "list-late-skill",
            json!({"action":"list","query":"late-skill"}),
        )
        .await
        .unwrap();
    let catalog: serde_json::Value = serde_json::from_str(&listed.output).unwrap();
    assert_eq!(catalog["total_matches"], 1);
    assert_eq!(catalog["skills"][0]["name"], "late-skill");

    let loaded = tool
        .execute(
            &context(),
            "load-late-skill",
            json!({"action":"load","name":"late-skill"}),
        )
        .await
        .unwrap();
    assert!(loaded.output.contains("Fresh instructions."));
}

#[tokio::test]
async fn load_requires_an_exact_discovered_name_and_rejects_path_traversal() {
    let workspace = tempdir().unwrap();
    let tool = tool(workspace.path());
    let result = tool
        .execute(
            &context(),
            "missing",
            json!({"action":"load","name":"../../secret"}),
        )
        .await;

    assert!(matches!(result, Err(ToolError::NotFound(_))));
}
