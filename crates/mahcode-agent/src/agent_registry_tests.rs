use super::AgentRegistry;
use tempfile::TempDir;

fn profile_md(name: &str, description: &str) -> String {
    format!("---\nname: {name}\ndescription: {description}\n---\nInstructions for {name}.")
}

#[test]
fn test_registry_discovers_codex_profiles_and_config_file_references() {
    let workspace = TempDir::new().unwrap();
    let codex_home = TempDir::new().unwrap();
    let project_agents = workspace.path().join(".codex/agents");
    std::fs::create_dir_all(&project_agents).unwrap();
    std::fs::write(
        project_agents.join("reviewer.toml"),
        "name = \"codex-reviewer\"\ndescription = \"Reviews code\"\nmodel = \"provider/model\"\ndeveloper_instructions = \"Review carefully.\"\n",
    )
    .unwrap();

    let referenced = workspace.path().join("profiles/planner.toml");
    std::fs::create_dir_all(referenced.parent().unwrap()).unwrap();
    std::fs::write(
        &referenced,
        "name = \"not-the-config-key\"\ndescription = \"File description\"\ndeveloper_instructions = \"Plan carefully.\"\n",
    )
    .unwrap();
    let project_codex_agents = workspace.path().join(".codex/agents");
    std::fs::create_dir_all(&project_codex_agents).unwrap();
    std::fs::write(
        project_codex_agents.join("project-planner.toml"),
        "name = \"project-planner\"\ndescription = \"Implicit directory definition\"\ndeveloper_instructions = \"Wrong profile.\"\n",
    )
    .unwrap();
    std::fs::write(
        workspace.path().join(".codex/config.toml"),
        "[agents.project-planner]\nconfig_file = \"../profiles/planner.toml\"\ndescription = \"Configured planner role\"\n",
    )
    .unwrap();

    let registry =
        AgentRegistry::discover_with_codex_home(workspace.path(), None, codex_home.path());
    let codex_profile = registry.get("codex-reviewer").unwrap();
    assert_eq!(codex_profile.system_prompt, "Review carefully.");
    assert_eq!(codex_profile.model.as_deref(), Some("provider/model"));
    let planner = registry.get("project-planner").unwrap();
    assert_eq!(planner.description, "Configured planner role");
    assert_eq!(planner.system_prompt, "Plan carefully.");
    assert!(registry.get("not-the-config-key").is_none());
    let planner_info = registry
        .list()
        .into_iter()
        .find(|agent| agent.name == "project-planner")
        .unwrap();
    assert_eq!(planner_info.source_path, referenced.canonicalize().unwrap());
    let info = registry
        .list()
        .into_iter()
        .find(|agent| agent.name == "codex-reviewer")
        .unwrap();
    assert_eq!(info.format, "toml");
    assert_eq!(info.source_path, project_agents.join("reviewer.toml"));
    assert!(
        !serde_json::to_string(&info)
            .unwrap()
            .contains("Review carefully")
    );
}

#[test]
fn test_project_agent_roots_override_codex_global_profile() {
    let workspace = TempDir::new().unwrap();
    let codex_home = TempDir::new().unwrap();
    let local = workspace.path().join(".mc/agents");
    let global = codex_home.path().join("agents");
    std::fs::create_dir_all(&local).unwrap();
    std::fs::create_dir_all(&global).unwrap();
    std::fs::write(local.join("same.md"), profile_md("same", "Project agent")).unwrap();
    std::fs::write(
        global.join("same.toml"),
        "name = \"same\"\ndescription = \"Global Codex agent\"\ndeveloper_instructions = \"Global prompt\"\n",
    )
    .unwrap();
    let registry =
        AgentRegistry::discover_with_codex_home(workspace.path(), None, codex_home.path());
    assert_eq!(registry.get("same").unwrap().description, "Project agent");
}
