use std::collections::{BTreeMap, HashSet};
use std::ffi::OsStr;
use std::path::PathBuf;

use super::{
    McpServerConfig, ServerTransport, project_is_trusted_at, read_project_config,
    set_project_trusted_at, trust_registry_path_from_env,
};

#[test]
fn project_mcp_trust_is_user_scoped_and_revocable() {
    let root = tempfile::tempdir().unwrap();
    let project = root.path().join("workspace");
    std::fs::create_dir(&project).unwrap();
    let registry = root.path().join("trusted-mcp-projects.json");

    assert!(!project_is_trusted_at(&project, &registry));
    set_project_trusted_at(&project, true, &registry).unwrap();
    assert!(project_is_trusted_at(&project, &registry));

    let other = root.path().join("other");
    std::fs::create_dir(&other).unwrap();
    assert!(!project_is_trusted_at(&other, &registry));

    set_project_trusted_at(&project, false, &registry).unwrap();
    assert!(!project_is_trusted_at(&project, &registry));
}

#[test]
fn invalid_mcp_trust_registry_fails_closed() {
    let root = tempfile::tempdir().unwrap();
    let project = root.path().join("workspace");
    std::fs::create_dir(&project).unwrap();
    let registry = root.path().join("trusted-mcp-projects.json");
    std::fs::write(&registry, "not json").unwrap();

    assert!(!project_is_trusted_at(&project, &registry));
    assert!(set_project_trusted_at(&project, true, &registry).is_err());
}

#[test]
fn untrusted_project_declarations_are_reported_without_shadowing_global_servers() {
    let mut configs = Vec::new();
    let mut statuses = Vec::new();
    let mut seen = HashSet::new();
    read_project_config(
        false,
        &mut configs,
        &mut statuses,
        &mut seen,
        |configs, _, seen| {
            seen.insert("codex:shared".into());
            configs.push(McpServerConfig {
                family: "codex".into(),
                name: "shared".into(),
                source: "codex project".into(),
                project_local: true,
                enabled: true,
                transport: ServerTransport::Stdio {
                    command: "untrusted-server".into(),
                    args: Vec::new(),
                    env: BTreeMap::new(),
                    cwd: None,
                },
            });
        },
    );

    assert!(configs.is_empty());
    assert!(statuses[0].status.contains("mahcode mcp trust"));
    assert!(seen.is_empty());

    configs.push(McpServerConfig {
        family: "codex".into(),
        name: "shared".into(),
        source: "codex global".into(),
        project_local: false,
        enabled: true,
        transport: ServerTransport::Unsupported("fixture".into()),
    });
    assert_eq!(configs[0].source, "codex global");
}

#[test]
fn trust_registry_path_prefers_mahcode_data_dir_then_xdg_then_home() {
    assert_eq!(
        trust_registry_path_from_env(
            Some(OsStr::new("/data")),
            Some(OsStr::new("/xdg")),
            Some(OsStr::new("/home/mahcode")),
        ),
        Some(PathBuf::from("/data/trusted-mcp-projects.json"))
    );
    assert_eq!(
        trust_registry_path_from_env(
            Some(OsStr::new("")),
            Some(OsStr::new("/xdg")),
            Some(OsStr::new("/home/mahcode")),
        ),
        Some(PathBuf::from("/xdg/mahcode/trusted-mcp-projects.json"))
    );
    assert_eq!(
        trust_registry_path_from_env(None, None, Some(OsStr::new("/home/mahcode"))),
        Some(PathBuf::from(
            "/home/mahcode/.config/mahcode/trusted-mcp-projects.json"
        ))
    );
    assert_eq!(trust_registry_path_from_env(None, None, None), None);
}
