//! `GET /api/skills` and `GET /api/agents` mention catalogs.

use std::path::Path;

use super::*;
use crate::routes_catalog::{CatalogSource, classify};

fn write_project_catalog(root: &Path) {
    let skill_dir = root.join(".mahcode/skills/ship-it");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: ship-it\ndescription: Ship the change\n---\nsecret skill body",
    )
    .unwrap();
    let agents_dir = root.join(".mahcode/agents");
    std::fs::create_dir_all(&agents_dir).unwrap();
    std::fs::write(
        agents_dir.join("catalog-probe.md"),
        "---\nname: catalog-probe\ndescription: Probes catalogs\nmodel: some/model\n---\nsecret agent prompt",
    )
    .unwrap();
}

fn find<'a>(list: &'a Value, name: &str) -> Option<&'a Value> {
    list.as_array()
        .expect("catalog response is an array")
        .iter()
        .find(|entry| entry["name"] == name)
}

#[tokio::test]
async fn skills_catalog_lists_project_user_and_builtin_sources() {
    let harness = harness().await;
    let workspace = TempDir::new().unwrap();
    write_project_catalog(workspace.path());
    let project_id = seed_project(&harness.router, workspace.path().to_str().unwrap(), "p").await;

    let body = response_json(
        &harness.router,
        Method::GET,
        &format!("/api/skills?project_id={project_id}"),
        None,
    )
    .await;
    let skill = find(&body, "ship-it").expect("project skill is listed");
    assert_eq!(skill["description"], "Ship the change");
    assert_eq!(skill["source"], "project");
    assert_eq!(find(&body, "automations").unwrap()["source"], "builtin");
    assert!(!body.to_string().contains("secret skill body"));
    assert!(!body.to_string().contains(workspace.path().to_str().unwrap()));

    // The session's project resolves the same workspace.
    let session_id = seed_session(&harness.router, &project_id, "s").await;
    let by_session = response_json(
        &harness.router,
        Method::GET,
        &format!("/api/skills?session_id={session_id}"),
        None,
    )
    .await;
    assert!(find(&by_session, "ship-it").is_some());

    // Without a project only built-in/user skills are discoverable.
    let global = response_json(&harness.router, Method::GET, "/api/skills", None).await;
    assert!(find(&global, "ship-it").is_none());
    assert!(find(&global, "skill-authoring").is_some());
}

#[tokio::test]
async fn agents_catalog_lists_project_agents_without_prompts() {
    let harness = harness().await;
    let workspace = TempDir::new().unwrap();
    write_project_catalog(workspace.path());
    let project_id = seed_project(&harness.router, workspace.path().to_str().unwrap(), "p").await;

    let body = response_json(
        &harness.router,
        Method::GET,
        &format!("/api/agents?project_id={project_id}"),
        None,
    )
    .await;
    let agent = find(&body, "catalog-probe").expect("project agent is listed");
    assert_eq!(agent["description"], "Probes catalogs");
    assert_eq!(agent["source"], "project");
    assert_eq!(agent["model"], "some/model");
    assert!(!body.to_string().contains("secret agent prompt"));

    let global = response_json(&harness.router, Method::GET, "/api/agents", None).await;
    assert!(global.is_array());
    assert!(find(&global, "catalog-probe").is_none());
}

#[tokio::test]
async fn catalogs_reject_unknown_project_and_malformed_session() {
    let harness = harness().await;
    let missing = request_status(
        &harness.router,
        Method::GET,
        "/api/skills?project_id=does-not-exist",
        None,
    )
    .await;
    assert_eq!(missing, StatusCode::NOT_FOUND);
    let malformed = request_status(&harness.router, Method::GET, "/api/agents?session_id=nope", None).await;
    assert_eq!(malformed, StatusCode::BAD_REQUEST);
    let unknown_session = request_status(
        &harness.router,
        Method::GET,
        &format!("/api/agents?session_id={UNKNOWN_ID}"),
        None,
    )
    .await;
    assert_eq!(unknown_session, StatusCode::NOT_FOUND);
}

#[test]
fn classify_by_location() {
    let root = Path::new("/work/proj");
    assert_eq!(
        classify(Path::new("bundled://mahcode/skills/automations"), Some(root)),
        CatalogSource::Builtin
    );
    assert_eq!(
        classify(Path::new("/work/proj/.mc/skills/a"), Some(root)),
        CatalogSource::Project
    );
    assert_eq!(
        classify(Path::new("/home/u/.config/mahcode/skills/a"), Some(root)),
        CatalogSource::User
    );
    assert_eq!(classify(Path::new("/work/proj/x"), None), CatalogSource::User);
}
