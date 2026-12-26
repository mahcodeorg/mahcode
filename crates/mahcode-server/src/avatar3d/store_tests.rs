use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::http::StatusCode;
use axum::routing::get;
use sha2::{Digest, Sha256};

use super::routes::{model_response, vrma_response};
use super::store::{ANIMATIONS, Catalog, CatalogModel, ModelError, ModelStore, animation_file, model_id_of_icon};

const BODY: &[u8] = b"a tiny stand-in for a model";

fn catalog(body: &[u8]) -> Catalog {
    Catalog {
        base_url: "http://unused".into(),
        models: vec![CatalogModel {
            id: "miku".into(),
            file: "models/miku.vrm".into(),
            size_bytes: body.len() as u64,
            sha256: hex::encode(Sha256::digest(body)),
        }],
    }
}

/// Serves `body` for the model and counts the requests.
async fn mirror(body: &'static [u8]) -> (String, Arc<AtomicUsize>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let counted = hits.clone();
    let app = Router::new().route(
        "/models/miku.vrm",
        get(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            async move { body }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, hits)
}

#[test]
fn built_in_catalog_matches_the_repository_models() {
    let catalog = Catalog::built_in().unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/avatars-3d");
    assert!(!catalog.models.is_empty());
    for model in catalog.models {
        let bytes = std::fs::read(root.join(&model.file)).unwrap();
        assert_eq!(bytes.len() as u64, model.size_bytes, "{}", model.id);
        assert_eq!(hex::encode(Sha256::digest(&bytes)), model.sha256, "{}", model.id);
    }
}

#[test]
fn only_3d_icons_name_a_model() {
    assert_eq!(model_id_of_icon("3d:miku"), Some("miku"));
    assert_eq!(model_id_of_icon("avatar:200"), None);
    assert_eq!(model_id_of_icon("3d:"), None);
}

#[tokio::test]
async fn downloads_once_and_then_serves_from_disk() {
    let (url, hits) = mirror(BODY).await;
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::new(catalog(BODY), dir.path().into(), Some(url));
    assert_eq!(store.load("miku").await.unwrap(), BODY);
    assert_eq!(store.load("miku").await.unwrap(), BODY);
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    // Offline later: a new store with an unreachable mirror still has it.
    let offline = ModelStore::new(catalog(BODY), dir.path().into(), Some("http://127.0.0.1:1".into()));
    assert_eq!(offline.load("miku").await.unwrap(), BODY);
}

#[tokio::test]
async fn a_damaged_cache_is_fetched_again() {
    let (url, hits) = mirror(BODY).await;
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::new(catalog(BODY), dir.path().into(), Some(url));
    store.load("miku").await.unwrap();
    let file = std::fs::read_dir(dir.path()).unwrap().next().unwrap().unwrap().path();
    std::fs::write(&file, b"broken").unwrap();
    assert_eq!(store.load("miku").await.unwrap(), BODY);
    assert_eq!(hits.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn wrong_contents_are_refused_and_not_kept() {
    for served in [&b"a tiny stand-in for a modeX"[..], &[b'x'; 500][..]] {
        let (url, _) = mirror(served.to_vec().leak()).await;
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(catalog(BODY), dir.path().into(), Some(url));
        assert!(matches!(store.load("miku").await, Err(ModelError::Download(_))));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}

#[tokio::test]
async fn only_catalog_ids_are_served() {
    let (url, hits) = mirror(BODY).await;
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(ModelStore::new(catalog(BODY), dir.path().into(), Some(url)));
    for id in ["other", "../miku", "models/miku.vrm", "http://example.com/x"] {
        assert_eq!(model_response(store.clone(), id).await.status(), StatusCode::NOT_FOUND, "{id}");
    }
    assert_eq!(hits.load(Ordering::SeqCst), 0);
    assert_eq!(model_response(store, "miku").await.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_failed_download_is_a_gateway_error() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(ModelStore::new(
        catalog(BODY),
        dir.path().into(),
        Some("http://127.0.0.1:1".into()),
    ));
    assert_eq!(model_response(store, "miku").await.status(), StatusCode::BAD_GATEWAY);
}

#[test]
fn built_in_vrma_clips_match_allowlist() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/avatars-3d/vrma");
    assert_eq!(ANIMATIONS.len(), 11);
    for (id, file) in ANIMATIONS {
        assert_eq!(animation_file(id), Some(*file));
        let path = root.join(file);
        assert!(path.is_file(), "missing VRMA clip {id}: {}", path.display());
    }
    assert_eq!(animation_file("unknown"), None);
    assert_eq!(animation_file("Jump.vrma"), None);
    assert_eq!(animation_file("../Jump.vrma"), None);
}

#[tokio::test]
async fn vrma_downloads_once_caches_and_rejects_unknown_clips() {
    let hits = Arc::new(AtomicUsize::new(0));
    let counted = hits.clone();
    let app = Router::new().route(
        "/vrma/Jump.vrma",
        get(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            async move { b"fake-vrma-bytes" }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(ModelStore::new(catalog(BODY), dir.path().into(), Some(url)));

    for bad in ["unknown", "Jump.vrma", "../Jump.vrma", "walk"] {
        assert_eq!(vrma_response(store.clone(), bad).await.status(), StatusCode::NOT_FOUND, "{bad}");
    }
    assert_eq!(hits.load(Ordering::SeqCst), 0);

    let first = vrma_response(store.clone(), "jump").await;
    assert_eq!(first.status(), StatusCode::OK);
    let second = vrma_response(store, "jump").await;
    assert_eq!(second.status(), StatusCode::OK);
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    assert!(dir.path().join("vrma/Jump.vrma").is_file());
}
