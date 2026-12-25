use std::sync::Arc;

use axum::Router;
use axum::routing::get;

use super::*;
use crate::voice::VoiceState;

const BODY: &[u8] = b"a very small model";

async fn server() -> String {
    let router = Router::new()
        .route("/model", get(|| async { BODY }))
        .route("/longer", get(|| async { [BODY, BODY].concat() }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    url
}

fn store(dir: &Path, url: String, sha256: String) -> Arc<ModelStore> {
    let file = ModelFile {
        name: "m.gguf".into(),
        url,
        size: BODY.len() as u64,
        sha256,
    };
    Arc::new(ModelStore::with_file(dir.to_path_buf(), file))
}

async fn settled(store: &Arc<ModelStore>) -> (VoiceState, u64, Option<String>) {
    for _ in 0..500 {
        let progress = store.progress();
        if progress.0 != VoiceState::Downloading {
            return progress;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the download did not end");
}

fn hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

#[tokio::test]
async fn a_checked_download_is_kept_and_delete_removes_only_it() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("settings.json"), "{}").unwrap();
    let store = store(dir.path(), format!("{base}/model"), hash(BODY));
    assert_eq!(store.progress().0, VoiceState::Off);
    store.start_download();
    assert_eq!(settled(&store).await.0, VoiceState::Ready);
    assert_eq!(std::fs::read(store.path()).unwrap(), BODY);
    store.delete().unwrap();
    assert_eq!(store.progress().0, VoiceState::Off);
    assert!(!store.path().exists());
    assert!(dir.path().join("settings.json").exists());
}

#[tokio::test]
async fn a_wrong_or_oversized_file_is_not_kept() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    for (path, sha256, why) in [
        ("model", hash(b"another"), "checksum"),
        ("longer", hash(BODY), "larger"),
        ("missing", hash(BODY), "download failed"),
    ] {
        let store = store(dir.path(), format!("{base}/{path}"), sha256);
        store.start_download();
        let (state, _, error) = settled(&store).await;
        assert_eq!(state, VoiceState::Failed, "{path}");
        assert!(error.unwrap().contains(why), "{path}");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "{path}");
    }
}

#[test]
fn the_pinned_file_is_fetched_over_https() {
    let file = file();
    assert!(file.url.starts_with("https://huggingface.co/"));
    assert_eq!((file.sha256.len(), file.size), (64, SIZE));
}
