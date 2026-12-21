use std::process::Command;
use std::sync::Arc;

use mahcode_agent::{ChildWorkspaceProvisioner, ChildWorkspaceRequest, ChildWorkspaceTarget};
use mahcode_core::{EventBus, SessionId, SystemEvent};
use serde_json::{Map, Value, json};
use tempfile::TempDir;

use crate::db::{Database, ProjectRecord};
use crate::mcp::ERR_INVALID_PARAMS;
use crate::mcp_tools::handle_create_session_in;
use crate::workspace_launch::{ServerChildWorkspaces, session_workspace_id, slugify_title};
use crate::{AppState, TranscriptManager};

fn init_repo(dir: &std::path::Path) {
    std::fs::create_dir_all(dir).unwrap();
    let run = |args: &[&str]| {
        let ok = Command::new("git").args(args).current_dir(dir).status().unwrap();
        assert!(ok.success(), "git {args:?}");
    };
    run(&["init", "-b", "main"]);
    run(&["config", "user.email", "t@example.com"]);
    run(&["config", "user.name", "T"]);
    std::fs::write(dir.join("README.md"), "hi\n").unwrap();
    run(&["add", "README.md"]);
    run(&["commit", "-m", "init"]);
}

struct Fixture {
    state: AppState,
    root: TempDir,
    data: TempDir,
}

impl Fixture {
    fn repo(&self, name: &str) -> String {
        // Canonical, like `create_session` resolves `directory` (macOS: /var → /private/var).
        canonical_root(&self.root).join(name).to_string_lossy().into_owned()
    }

    async fn create(&self, value: Value) -> Result<Value, (i64, String)> {
        let args: Map<String, Value> = value.as_object().unwrap().clone();
        handle_create_session_in(&self.state, &args, self.data.path())
            .await
            .map_err(|(code, msg, _)| (code, msg))
    }

    fn working_dir(&self, session: &str) -> Option<String> {
        let id = SessionId(session.parse().unwrap());
        self.state
            .db
            .lock()
            .query_row("SELECT working_dir FROM sessions WHERE id = ?1", [id.0], |r| r.get(0))
            .unwrap()
    }
}

fn canonical_root(root: &TempDir) -> std::path::PathBuf {
    root.path().canonicalize().unwrap()
}

fn fixture() -> Fixture {
    let root = TempDir::new().unwrap();
    let data = TempDir::new().unwrap();
    let state = AppState {
        db: Arc::new(Database::open_in_memory().unwrap()),
        transcript_mgr: Arc::new(TranscriptManager::new(root.path())),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models: Default::default(),
        discovered_models: Arc::default(),
        default_model: None,
        max_provider_retries: 0,
        event_bus: EventBus::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    for name in ["repo-a", "repo-b"] {
        let path = canonical_root(&root).join(name);
        init_repo(&path);
        state
            .db
            .insert_project(&ProjectRecord {
                id: name.into(),
                path: path.to_string_lossy().into_owned(),
                name: name.into(),
                created_at: chrono::Utc::now(),
            })
            .unwrap();
    }
    Fixture { state, root, data }
}

fn sid(value: &Value) -> String {
    value["id"].as_str().expect("session id").to_string()
}

#[test]
fn slugify_title_normalizes() {
    assert_eq!(slugify_title("Fix the Login Bug!").as_deref(), Some("fix-the-login-bug"));
    assert_eq!(slugify_title("  --  "), None);
    assert!(slugify_title(&"a".repeat(100)).unwrap().len() <= 40);
}

#[tokio::test]
async fn new_workspace_records_lineage_and_places_session() {
    let fx = fixture();
    let mut events = fx.state.event_bus.subscribe();
    let owner = fx.create(json!({ "directory": fx.repo("repo-a") })).await.unwrap();
    let owner_id = sid(&owner);
    let owner_ws = session_workspace_id(&fx.state, &SessionId(owner_id.parse().unwrap()))
        .expect("owner in primary workspace");

    let out = fx
        .create(json!({
            "parent_session_id": owner_id,
            "title": "Fix the Login Bug!",
            "workspace": "new"
        }))
        .await
        .unwrap();
    let ws_id = out["workspace_id"].as_str().unwrap().to_string();
    let ws = fx.state.db.get_workspace(&ws_id).unwrap().unwrap();

    assert_eq!(ws.name, "fix-the-login-bug");
    assert_eq!(ws.project_id, "repo-a");
    assert_eq!(ws.parent_workspace_id.as_deref(), Some(owner_ws.as_str()));
    assert_eq!(ws.created_by_session_id.as_deref(), Some(owner_id.as_str()));
    assert!(std::path::Path::new(&ws.path).join("README.md").is_file());
    assert!(ws.path.starts_with(fx.data.path().to_string_lossy().as_ref()));

    let child_id = sid(&out);
    let child = SessionId(child_id.parse().unwrap());
    assert_eq!(session_workspace_id(&fx.state, &child).as_deref(), Some(ws_id.as_str()));
    assert_eq!(fx.working_dir(&child_id).as_deref(), Some(ws.path.as_str()));

    let mut saw_created = false;
    while let Ok(event) = events.try_recv() {
        if let SystemEvent::WorkspaceCreated { workspace } = event {
            assert_eq!(workspace["id"], json!(ws_id));
            saw_created = true;
        }
    }
    assert!(saw_created, "WorkspaceCreated must be published");

    // Same title again: slug is deduplicated.
    let again = fx
        .create(json!({ "parent_session_id": owner_id, "title": "Fix the Login Bug!", "workspace": "new" }))
        .await
        .unwrap();
    assert_eq!(again["workspace"]["name"], json!("fix-the-login-bug-2"));
}

#[tokio::test]
async fn existing_workspace_must_belong_to_the_same_project() {
    let fx = fixture();
    let a = fx.create(json!({ "directory": fx.repo("repo-a"), "workspace": "new", "title": "a" })).await.unwrap();
    let a_ws = a["workspace_id"].as_str().unwrap().to_string();
    let b_primary = {
        fx.create(json!({ "directory": fx.repo("repo-b") })).await.unwrap();
        fx.state.db.ensure_primary_workspace("repo-b").unwrap().id
    };

    let (code, msg) = fx
        .create(json!({ "directory": fx.repo("repo-b"), "workspace": { "id": a_ws } }))
        .await
        .unwrap_err();
    assert_eq!(code, ERR_INVALID_PARAMS);
    assert!(msg.contains("different project"), "{msg}");

    let (code, msg) = fx
        .create(json!({ "directory": fx.repo("repo-a"), "workspace": { "id": "nope" } }))
        .await
        .unwrap_err();
    assert_eq!(code, ERR_INVALID_PARAMS);
    assert!(msg.contains("not found"), "{msg}");

    let ok = fx
        .create(json!({ "directory": fx.repo("repo-a"), "workspace": { "id": a_ws } }))
        .await
        .unwrap();
    assert_eq!(ok["workspace_id"], json!(a_ws));
    let ok_b = fx
        .create(json!({ "directory": fx.repo("repo-b"), "workspace": { "id": b_primary } }))
        .await
        .unwrap();
    assert_eq!(ok_b["workspace_id"], json!(b_primary));

    let (code, _) = fx.create(json!({ "workspace": "elsewhere" })).await.unwrap_err();
    assert_eq!(code, ERR_INVALID_PARAMS);
}

#[tokio::test]
async fn current_workspace_is_unchanged() {
    let fx = fixture();
    for args in [
        json!({ "directory": fx.repo("repo-a") }),
        json!({ "directory": fx.repo("repo-a"), "workspace": "current" }),
    ] {
        let out = fx.create(args).await.unwrap();
        assert!(out.get("workspace").is_none());
        assert_eq!(fx.working_dir(&sid(&out)), None);
    }
    let all = fx.state.db.list_workspaces("repo-a", true, true).unwrap();
    assert_eq!(all.len(), 1, "no extra workspace created");
}

#[tokio::test]
async fn subagent_provisioner_creates_child_workspace_and_places_child() {
    let fx = fixture();
    let owner = fx.create(json!({ "directory": fx.repo("repo-a") })).await.unwrap();
    let owner_id = SessionId(sid(&owner).parse().unwrap());
    let child = fx.create(json!({ "directory": fx.repo("repo-a"), "parent_session_id": owner_id.to_string() })).await.unwrap();
    let child_id = SessionId(sid(&child).parse().unwrap());

    let provisioner = ServerChildWorkspaces {
        state: fx.state.clone(),
        data_dir: fx.data.path().to_path_buf(),
    };
    let ws = provisioner
        .provision(ChildWorkspaceRequest {
            parent_session_id: owner_id,
            display_name: "Index Builder".into(),
            target: ChildWorkspaceTarget::New,
        })
        .await
        .unwrap();
    let record = fx.state.db.get_workspace(&ws.workspace_id).unwrap().unwrap();
    assert_eq!(record.name, "index-builder");
    assert_eq!(record.created_by_session_id.as_deref(), Some(owner_id.to_string().as_str()));
    assert_eq!(
        record.parent_workspace_id,
        session_workspace_id(&fx.state, &owner_id)
    );
    provisioner.place_child(child_id, &ws).unwrap();
    assert_eq!(session_workspace_id(&fx.state, &child_id), Some(ws.workspace_id.clone()));

    let err = provisioner
        .provision(ChildWorkspaceRequest {
            parent_session_id: owner_id,
            display_name: "x".into(),
            target: ChildWorkspaceTarget::Existing("missing".into()),
        })
        .await
        .unwrap_err();
    assert!(err.contains("not found"));
}
