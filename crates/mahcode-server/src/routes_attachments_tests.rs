//! Tests for the session image attachment routes.

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use base64::Engine;
use chrono::Utc;
use mahcode_core::{Session, SessionId, SessionStatus};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::routes::{AppState, build_router};
use crate::routes_attachments::{
    AttachmentRecord, MAX_ATTACHMENT_BYTES, attachment_mime, sniff_image,
};
use crate::{Database, ProjectRecord, TranscriptManager};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR-not-a-real-image";

struct Fixture {
    router: Router,
    transcript_mgr: Arc<TranscriptManager>,
    session_id: SessionId,
    _dir: TempDir,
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
        db,
        transcript_mgr: Arc::clone(&transcript_mgr),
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
        transcript_mgr,
        session_id,
        _dir: dir,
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

fn upload(session: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri(format!("/api/sessions/{session}/attachments"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .expect("request")
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

#[tokio::test]
async fn upload_stores_image_and_returns_absolute_path() {
    let fx = fixture();
    let (status, body, _) = send(
        &fx.router,
        upload(&fx.session_id.to_string(), json!({ "data": b64(PNG), "mime_type": "image/png" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let record: AttachmentRecord = serde_json::from_slice(&body).expect("record");
    assert_eq!(record.mime_type, "image/png");
    assert_eq!(record.size, PNG.len());
    assert!(record.name.ends_with(".png"));
    let path = std::path::Path::new(&record.path);
    assert!(path.is_absolute());
    assert!(path.starts_with(fx.transcript_mgr.attachments_dir(&fx.session_id)));
    assert_eq!(std::fs::read(path).expect("stored"), PNG);

    let (status, bytes, content_type) = send(
        &fx.router,
        Request::get(format!("/api/sessions/{}/attachments/{}", fx.session_id, record.name))
            .body(Body::empty())
            .expect("request"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(content_type.as_deref(), Some("image/png"));
    assert_eq!(bytes, PNG);
}

#[tokio::test]
async fn upload_accepts_data_url_prefix() {
    let fx = fixture();
    let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];
    let data = format!("data:image/jpeg;base64,{}", b64(&jpeg));
    let (status, body, _) =
        send(&fx.router, upload(&fx.session_id.to_string(), json!({ "data": data }))).await;
    assert_eq!(status, StatusCode::CREATED);
    let record: AttachmentRecord = serde_json::from_slice(&body).expect("record");
    assert_eq!(record.mime_type, "image/jpeg");
    assert!(record.name.ends_with(".jpg"));
}

#[tokio::test]
async fn upload_rejects_non_images_bad_base64_and_unknown_sessions() {
    let fx = fixture();
    let sid = fx.session_id.to_string();
    let (status, _, _) =
        send(&fx.router, upload(&sid, json!({ "data": b64(b"#!/bin/sh\necho hi") }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _, _) = send(&fx.router, upload(&sid, json!({ "data": "%%%" }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _, _) = send(&fx.router, upload(&sid, json!({ "data": "" }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let unknown = SessionId::new().to_string();
    let (status, _, _) = send(&fx.router, upload(&unknown, json!({ "data": b64(PNG) }))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn upload_rejects_oversized_images() {
    let fx = fixture();
    let mut big = PNG.to_vec();
    big.resize(MAX_ATTACHMENT_BYTES + 1, 0);
    let (status, _, _) =
        send(&fx.router, upload(&fx.session_id.to_string(), json!({ "data": b64(&big) }))).await;
    assert!(
        status == StatusCode::BAD_REQUEST || status == StatusCode::PAYLOAD_TOO_LARGE,
        "unexpected {status}"
    );
}

#[tokio::test]
async fn upload_accepts_multi_megabyte_images() {
    let fx = fixture();
    let mut big = PNG.to_vec();
    big.resize(6 * 1024 * 1024, 7);
    let (status, _, _) =
        send(&fx.router, upload(&fx.session_id.to_string(), json!({ "data": b64(&big) }))).await;
    assert_eq!(status, StatusCode::CREATED);
}

#[tokio::test]
async fn download_rejects_traversal_and_missing_files() {
    let fx = fixture();
    let sid = fx.session_id;
    for name in ["..%2Fmahcode.db", "notes.txt", "x.png"] {
        let (status, _, _) = send(
            &fx.router,
            Request::get(format!("/api/sessions/{sid}/attachments/{name}"))
                .body(Body::empty())
                .expect("request"),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{name}");
    }
    let missing = format!("{}.png", uuid::Uuid::new_v4());
    let (status, _, _) = send(
        &fx.router,
        Request::get(format!("/api/sessions/{sid}/attachments/{missing}"))
            .body(Body::empty())
            .expect("request"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[test]
fn sniff_and_name_validation() {
    assert_eq!(sniff_image(PNG), Some(("image/png", "png")));
    assert_eq!(sniff_image(b"GIF89a...."), Some(("image/gif", "gif")));
    assert_eq!(sniff_image(b"RIFF\0\0\0\0WEBPVP8 "), Some(("image/webp", "webp")));
    assert_eq!(sniff_image(b"<svg/>"), None);
    let id = uuid::Uuid::new_v4();
    assert_eq!(attachment_mime(&format!("{id}.webp")), Some("image/webp"));
    assert_eq!(attachment_mime(&format!("{}.png", id.simple())), None);
    assert_eq!(attachment_mime(&format!("{id}.svg")), None);
}

#[test]
fn deleting_a_session_removes_its_attachments() {
    let dir = TempDir::new().expect("temp dir");
    let mgr = TranscriptManager::new(dir.path());
    let sid = SessionId::new();
    let attachments = mgr.attachments_dir(&sid);
    std::fs::create_dir_all(&attachments).expect("dir");
    std::fs::write(attachments.join("a.png"), PNG).expect("file");
    mgr.delete_sessions(&[sid]).expect("deleted");
    assert!(!attachments.exists());
    mgr.delete_sessions(&[sid]).expect("idempotent");
}
