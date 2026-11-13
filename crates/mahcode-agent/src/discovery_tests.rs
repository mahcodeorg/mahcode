use std::fs;

use tempfile::tempdir;

use crate::discovery::{SkillRegistry, instruction_files};

#[test]
fn instruction_selection_prefers_uppercase_and_child_fallback_is_deterministic() {
    let workspace = tempdir().unwrap();
    fs::write(workspace.path().join("Agents.md"), "title case").unwrap();
    let selected = instruction_files(workspace.path(), false);
    assert_eq!(selected.len(), 1);
    assert_eq!(
        fs::read_to_string(workspace.path().join(&selected[0])).unwrap(),
        "title case"
    );
    fs::write(workspace.path().join("AGENTS.md"), "uppercase").unwrap();
    let selected = instruction_files(workspace.path(), false);
    assert_eq!(
        fs::read_to_string(workspace.path().join(&selected[0])).unwrap(),
        "uppercase"
    );
    let selected = instruction_files(workspace.path(), true);
    assert_eq!(
        fs::read_to_string(workspace.path().join(&selected[0])).unwrap(),
        "uppercase"
    );
    fs::write(workspace.path().join("SubAgents.md"), "child").unwrap();
    let selected = instruction_files(workspace.path(), true);
    assert_eq!(
        fs::read_to_string(workspace.path().join(&selected[0])).unwrap(),
        "child"
    );
    fs::write(workspace.path().join("SUBAGENTS.md"), "child uppercase").unwrap();
    let selected = instruction_files(workspace.path(), true);
    assert_eq!(
        fs::read_to_string(workspace.path().join(&selected[0])).unwrap(),
        "child uppercase"
    );
}

#[test]
fn skill_registry_prefers_mc_and_loads_only_recognized_deduped_mentions() {
    let workspace = tempdir().unwrap();
    write_skill(workspace.path(), ".mc/skills/review", "Review from mc");
    write_skill(workspace.path(), ".mahcode/skills/review", "Lower priority");
    write_skill(workspace.path(), ".mc/skills/write", "Writes safely");
    let mismatched_dir = workspace.path().join(".mc/skills/folder-name");
    fs::create_dir_all(&mismatched_dir).unwrap();
    fs::write(
        mismatched_dir.join("SKILL.md"),
        "---\nname: different-name\ndescription: Invalid layout\n---\nbody",
    )
    .unwrap();

    let registry = SkillRegistry::discover(workspace.path());
    let skills = registry.list();
    assert!(!skills.iter().any(|skill| skill.name == "different-name"));
    let review = skills.iter().find(|skill| skill.name == "review").unwrap();
    assert_eq!(review.description, "Review from mc");
    assert!(review.source_dir.ends_with(".mc/skills/review"));

    let context =
        registry.selected_context("@review and @review, then email a@write.com and @missing");
    assert!(context.contains("selected skill: review"));
    assert!(!context.contains("Lower priority"));
    assert!(!context.contains("selected skill: write"));
    assert_eq!(context.matches("selected skill: review").count(), 1);
    assert!(
        registry
            .selected_context("@ @review")
            .contains("selected skill: review")
    );
}

#[test]
fn watchdog_authoring_is_available_as_a_built_in_skill() {
    let workspace = tempdir().unwrap();
    let registry = SkillRegistry::discover(workspace.path());
    let info = registry
        .list()
        .into_iter()
        .find(|skill| skill.name == "watchdog-authoring")
        .expect("built-in watchdog skill should be listed");
    assert!(info.source_dir.to_string_lossy().starts_with("bundled://"));
    let loaded = registry.load("watchdog-authoring").unwrap().unwrap();
    assert!(loaded.instructions.contains(".mc/watchdog.md"));
    assert!(loaded.instructions.contains("/watchdog on"));
    assert!(loaded.instructions.contains("/watchdog off"));
}

#[test]
fn large_skill_body_exceeding_previous_budget_is_not_truncated() {
    let workspace = tempfile::tempdir().unwrap();
    let skill_dir = workspace.path().join(".mc").join("skills").join("large-skill");
    fs::create_dir_all(&skill_dir).unwrap();

    let long_body = "x".repeat(128 * 1024); // 128 KiB
    let content = format!("---\nname: large-skill\ndescription: large test skill\n---\n{long_body}");
    fs::write(skill_dir.join("SKILL.md"), content).unwrap();

    let registry = SkillRegistry::discover(workspace.path());
    let loaded = registry.load("large-skill").unwrap().unwrap();
    assert_eq!(loaded.instructions.len(), 128 * 1024);
    assert_eq!(loaded.instructions, long_body);

    let context = registry.selected_context("@large-skill please help");
    assert!(context.contains("--- selected skill: large-skill ---"));
    assert!(context.contains(&long_body));
}

fn write_skill(root: &std::path::Path, relative: &str, description: &str) {
    let dir = root.join(relative);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        format!(
            "---\nname: {}\ndescription: {description}\n---\nbody for {description}\n",
            dir.file_name().unwrap().to_string_lossy()
        ),
    )
    .unwrap();
}

#[test]
fn automations_is_available_as_a_built_in_skill() {
    let workspace = tempdir().unwrap();
    let registry = SkillRegistry::discover(workspace.path());
    assert!(registry.list().into_iter().any(|skill| skill.name == "automations"));
    let loaded = registry.load("automations").unwrap().unwrap();
    for needle in ["\"type\":\"cron\"", "\"type\":\"interval\"", "\"type\":\"once\"", "MON#1", "session_ttl_seconds", "catch_up", "preview_schedule"] {
        assert!(loaded.instructions.contains(needle), "{needle}");
    }
}
