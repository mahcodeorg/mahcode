use std::sync::Arc;

use axum::Router;
use axum::routing::post;

use super::*;

fn voice(dir: &Path, home: &Path) -> LocalVoice {
    let store = Arc::new(ModelStore::new(dir.to_path_buf()));
    LocalVoice::with(dir.to_path_buf(), store, Some(home.to_path_buf()))
}

fn parakeet(file: Option<&Path>) -> Settings {
    Settings {
        file: file.map(|f| f.to_str().unwrap().to_string()),
        ..Settings::default()
    }
}

#[tokio::test]
async fn an_existing_model_is_offered_and_never_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let theirs = home
        .path()
        .join(".local/share/superwhisper/models")
        .join(FILE_NAME);
    std::fs::create_dir_all(theirs.parent().unwrap()).unwrap();
    std::fs::write(&theirs, "weights").unwrap();

    let local = voice(dir.path(), home.path());
    let status = local.status();
    assert_eq!(status.found.len(), 1);
    assert_eq!(status.found[0].path, theirs.to_str().unwrap());
    assert_eq!(status.disk_bytes, 0);

    // Chosen earlier (the engine checks a newly typed path).
    parakeet(Some(&theirs)).save(dir.path()).unwrap();
    let local = voice(dir.path(), home.path());
    if engine_supported() {
        assert_eq!(local.status().state, VoiceState::Ready);
    }
    local.delete().await.unwrap();
    assert_eq!(std::fs::read(&theirs).unwrap(), b"weights");

    std::fs::remove_file(&theirs).unwrap();
    if engine_supported() {
        assert_eq!(local.status().state, VoiceState::Missing);
        let turn = local.turn().await;
        assert_eq!(
            local.transcribe(&turn, Vec::new()).await,
            Err(VoiceError::ModelMissing)
        );
    }
}

#[tokio::test]
async fn a_file_that_is_no_model_is_refused_and_nothing_changes() {
    let dir = tempfile::tempdir().unwrap();
    let local = voice(dir.path(), dir.path());
    let other = dir.path().join("notes.gguf");
    std::fs::write(&other, "not a model").unwrap();
    for file in [&other, &dir.path().join("absent"), Path::new("relative")] {
        assert!(local.configure(parakeet(Some(file))).await.is_err());
    }
    assert_ne!(local.status().state, VoiceState::Ready);
    assert_eq!(local.status().settings, Settings::default());
}

#[tokio::test]
async fn a_local_server_is_used_and_remembered() {
    let router = Router::new().route(
        "/v1/audio/transcriptions",
        post(|| async { r#"{"text":"from the server"}"# }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });

    let dir = tempfile::tempdir().unwrap();
    let local = voice(dir.path(), dir.path());
    let server = |url: &str, model: &str| Settings {
        engine: EngineKind::Server,
        server_url: url.into(),
        server_model: model.into(),
        ..Settings::default()
    };
    assert!(local.configure(server("http://8.8.8.8", "m")).await.is_err());
    assert!(local.configure(server(&url, " ")).await.is_err());
    local.configure(server(&url, "m")).await.unwrap();
    let local = voice(dir.path(), dir.path());
    assert_eq!(local.status().state, VoiceState::Ready);
    let (text, _) = local.test().await.unwrap();
    assert_eq!(text, "from the server");

    let turn = local.turn().await;
    let huge = vec![0; MAX_BYTES as usize + 1];
    assert_eq!(
        local.transcribe(&turn, huge).await,
        Err(VoiceError::TooLong)
    );
    let heard = local.transcribe(&turn, crate::voice::SAMPLE.to_vec()).await;
    assert_eq!(heard.unwrap().duration.as_secs(), 7);
}
