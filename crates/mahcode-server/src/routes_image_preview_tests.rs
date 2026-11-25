//! Tests for the session image preview route.

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use chrono::Utc;
use mahcode_core::{Message, Session, SessionId, SessionStatus};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::routes::{AppState, build_router};
use crate::{Database, ProjectRecord, TranscriptManager};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR-not-a-real-image";

struct Fixture {
    router: Router,
    db: Arc<Database>,
    session_id: SessionId,
    dir: TempDir,
}

fn fixture() -> Fixture {
    let db = Arc::new(Database::open_in_memory().expect("database opens"));
    let dir = TempDir::new().expect("temp dir");
    let transcript_mgr = Arc::new(TranscriptManager::new(dir.path().join("transcripts")));
    let now = Utc::now();
    let project = ProjectRecord {
        id: uuid::Uuid::new_v4().to_string(),
        path: dir.path().to_string_lossy().into_owned(),
        name: "p".into(),
        created_at: now,
    };
    db.insert_project(&project).expect("project inserted");
    let session_id = SessionId::new();
    let session = Session {
        id: session_id,
        project_id: project.id.clone(),
        parent_session_id: None,
        agent: "build".into(),
        title: Some("t".into()),
        status: SessionStatus::Idle,
        messages: Vec::new(),
        created_at: now,
        updated_at: now,
    };
    db.insert_session(&session).expect("session inserted");
    let state = AppState {
        db: Arc::clone(&db),
        transcript_mgr,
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
        max_provider_retries: 10,
        event_bus: Default::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    Fixture {
        router: build_router(state),
        db,
        session_id,
        dir,
    }
}

async fn send(router: &Router, request: Request<Body>) -> (StatusCode, Vec<u8>, Option<String>) {
    let response = router.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let body = to_bytes(response.into_body(), 64 * 1024 * 1024)
        .await
        .expect("body")
        .to_vec();
    (status, body, content_type)
}

fn get(f: &Fixture, path: &str) -> Request<Body> {
    let encoded: String = url::form_urlencoded::byte_serialize(path.as_bytes()).collect();
    Request::builder()
        .uri(format!("/api/sessions/{}/image?path={encoded}", f.session_id))
        .body(Body::empty())
        .expect("request")
}

fn mention(f: &Fixture, text: &str) {
    f.db
        .insert_message(&Message::assistant(f.session_id, text))
        .expect("message inserted");
}

fn write_file(f: &Fixture, name: &str, bytes: &[u8]) -> String {
    let path = f.dir.path().join(name);
    std::fs::write(&path, bytes).expect("write");
    path.to_string_lossy().into_owned()
}

#[tokio::test]
async fn serves_png_referenced_in_message() {
    let f = fixture();
    let path = write_file(&f, "shot.png", PNG);
    mention(&f, &format!("Saved screenshot to {path}."));
    let (status, body, content_type) = send(&f.router, get(&f, &path)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, PNG);
    assert_eq!(content_type.as_deref(), Some("image/png"));
}

#[tokio::test]
async fn sets_private_cache_header() {
    let f = fixture();
    let path = write_file(&f, "shot.png", PNG);
    mention(&f, &path);
    let response = f.router.clone().oneshot(get(&f, &path)).await.expect("response");
    assert_eq!(
        response.headers().get(header::CACHE_CONTROL).unwrap(),
        "private, max-age=60"
    );
}

#[tokio::test]
async fn unreferenced_path_is_not_found() {
    let f = fixture();
    let path = write_file(&f, "shot.png", PNG);
    mention(&f, "nothing to see");
    let (status, _, _) = send(&f.router, get(&f, &path)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn relative_path_is_bad_request() {
    let f = fixture();
    mention(&f, "shot.png");
    let (status, _, _) = send(&f.router, get(&f, "shot.png")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn parent_dir_component_is_rejected() {
    let f = fixture();
    let path = write_file(&f, "shot.png", PNG);
    let sneaky = format!("{}/../{}", f.dir.path().display(), "shot.png");
    mention(&f, &format!("{path} {sneaky}"));
    let (status, _, _) = send(&f.router, get(&f, &sneaky)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn referenced_non_image_is_not_found() {
    let f = fixture();
    let path = write_file(&f, "notes.txt", b"plain text secrets");
    mention(&f, &path);
    let (status, body, _) = send(&f.router, get(&f, &path)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!String::from_utf8_lossy(&body).contains("secrets"));
}

#[tokio::test]
async fn referenced_missing_file_is_not_found() {
    let f = fixture();
    let path = f.dir.path().join("gone.png").to_string_lossy().into_owned();
    mention(&f, &path);
    let (status, _, _) = send(&f.router, get(&f, &path)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn like_wildcards_do_not_match_unrelated_text() {
    let f = fixture();
    let path = write_file(&f, "a_b.png", PNG);
    // `_` and `%` would match these under LIKE; `instr` must not.
    mention(&f, &path.replace("a_b", "axb"));
    let (status, _, _) = send(&f.router, get(&f, &path)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let wildcard = format!("{}/%.png", f.dir.path().display());
    let (status, _, _) = send(&f.router, get(&f, &wildcard)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn invalid_session_id_is_bad_request() {
    let f = fixture();
    let request = Request::builder()
        .uri("/api/sessions/not-a-uuid/image?path=%2Ftmp%2Fx.png")
        .body(Body::empty())
        .expect("request");
    let (status, _, _) = send(&f.router, request).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn path_mentioned_in_child_session_is_served() {
    let f = fixture();
    let path = write_file(&f, "child.png", PNG);
    let parent = f.db.get_session(&f.session_id).unwrap().unwrap();
    let child_id = SessionId::new();
    let now = Utc::now();
    f.db.insert_session(&Session {
        id: child_id,
        project_id: parent.project_id.clone(),
        parent_session_id: Some(f.session_id),
        agent: "explore".into(),
        title: None,
        status: SessionStatus::Idle,
        messages: Vec::new(),
        created_at: now,
        updated_at: now,
    })
    .unwrap();
    f.db.insert_message(&Message::assistant(child_id, &path)).unwrap();
    let (status, _, _) = send(&f.router, get(&f, &path)).await;
    assert_eq!(status, StatusCode::OK);
}
