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

#[test]
fn browser_skill_is_bundled_only_when_the_browser_module_is_installed() {
    let workspace = tempdir().unwrap();
    let config = tempdir().unwrap();
    let registry = SkillRegistry::discover_with_config(workspace.path(), config.path());
    assert!(!registry.list().iter().any(|skill| skill.name == "browser"));
    assert!(registry.load("browser").unwrap().is_none());

    fs::create_dir_all(config.path().join("browser")).unwrap();
    let registry = SkillRegistry::discover_with_config(workspace.path(), config.path());
    let info = registry
        .list()
        .into_iter()
        .find(|skill| skill.name == "browser")
        .expect("bundled browser skill should be listed");
    assert_eq!(info.source_dir.to_string_lossy(), "bundled://mahcode/skills/browser");
    assert!(info.description.contains("browser"));
    let loaded = registry.load("browser").unwrap().unwrap();
    for needle in ["untrusted", "stopped by user", "deny_domains", "createIfEmpty", "omitted"] {
        assert!(loaded.instructions.contains(needle), "{needle}");
    }
}

#[test]
fn project_and_user_browser_skills_override_the_bundled_one() {
    let workspace = tempdir().unwrap();
    let config = tempdir().unwrap();
    fs::create_dir_all(config.path().join("browser")).unwrap();
    write_skill(config.path(), "skills/browser", "User browser skill");
    let registry = SkillRegistry::discover_with_config(workspace.path(), config.path());
    let info = registry.list().into_iter().find(|skill| skill.name == "browser").unwrap();
    assert_eq!(info.description, "User browser skill");

    write_skill(workspace.path(), ".mc/skills/browser", "Project browser skill");
    let registry = SkillRegistry::discover_with_config(workspace.path(), config.path());
    let loaded = registry.load("browser").unwrap().unwrap();
    assert_eq!(loaded.info.description, "Project browser skill");
    assert!(loaded.instructions.contains("body for Project browser skill"));
}

#[test]
fn browser_skill_mentions_every_browser_tool() {
    let schemas = include_str!("../../mahcode-browser/src/tools/schemas.rs");
    let skill = include_str!("../skills/browser/SKILL.md");
    let mut tools: Vec<String> = schemas
        .lines()
        .filter_map(|line| line.trim().strip_prefix("name: \""))
        .filter_map(|rest| rest.split('"').next())
        .map(|name| format!("browser_{name}"))
        .collect();
    assert!(tools.len() >= 15, "schemas.rs parse found {tools:?}");
    tools.extend(["browser_list".to_owned(), "browser_select".to_owned()]);
    for tool in &tools {
        assert!(skill.contains(&format!("`{tool}`")), "{tool} missing from browser SKILL.md");
    }
}

#[test]
fn crlf_frontmatter_is_parsed_for_skills() {
    let workspace = tempdir().unwrap();
    let skill_dir = workspace.path().join(".mc/skills/crlf-skill");
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\r\nname: crlf-skill\r\ndescription: Skill with CRLF endings\r\n---\r\nBody line 1\r\nBody line 2\r\n",
    )
    .unwrap();

    let registry = SkillRegistry::discover(workspace.path());
    let info = registry
        .list()
        .into_iter()
        .find(|skill| skill.name == "crlf-skill")
        .expect("CRLF skill should be discovered");
    assert_eq!(info.description, "Skill with CRLF endings");
    let loaded = registry.load("crlf-skill").unwrap().unwrap();
    assert_eq!(loaded.instructions, "Body line 1\r\nBody line 2\r\n");

    let (fm, body) = super::split_frontmatter(
        "---\r\nname: mixed\r\ndescription: Mixed endings\r\n---\r\nbody\n",
    )
    .unwrap();
    assert_eq!(fm, "name: mixed\r\ndescription: Mixed endings");
    assert_eq!(body, "body\n");
}
