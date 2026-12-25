use axum::Router;
use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::routing::post;

use super::*;

#[tokio::test]
async fn only_this_computer_is_accepted() {
    for address in [
        "http://127.0.0.1:8000",
        "http://localhost:8000/v1",
        "https://[::1]:9/v1/audio/transcriptions",
        "http://127.9.9.9",
    ] {
        let found = endpoint(address).await.unwrap_or_else(|e| panic!("{address}: {e}"));
        assert_eq!(found.url.path(), PATH, "{address}");
    }
    for address in [
        "http://93.184.216.34/v1",
        "http://192.168.1.10:8000",
        "http://10.0.0.1",
        "http://0.0.0.0:8000",
        "http://[::ffff:93.184.216.34]",
        "http://169.254.169.254",
        "ftp://127.0.0.1",
        "http://user:secret@127.0.0.1",
        "http://127.0.0.1/?to=elsewhere",
        "127.0.0.1:8000",
        "",
    ] {
        assert!(endpoint(address).await.is_err(), "{address}");
    }
}

async fn serve(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    url
}

#[tokio::test]
async fn the_audio_and_model_name_are_sent_and_no_redirect_is_followed() {
    let router = Router::new()
        .route(
            PATH,
            post(|request: Request| async {
                let bytes = axum::body::to_bytes(request.into_body(), 1 << 20)
                    .await
                    .unwrap();
                let body = String::from_utf8_lossy(&bytes);
                assert!(body.contains("name=\"model\"\r\n\r\nmy-model\r\n"), "{body}");
                assert!(body.contains("filename=\"voice.wav\""));
                r#"{"text":" heard you "}"#
            }),
        )
        .route(
            "/moved/v1/audio/transcriptions",
            post(|| async {
                (
                    StatusCode::TEMPORARY_REDIRECT,
                    [(header::LOCATION, PATH)],
                )
            }),
        );
    let base = serve(router).await;
    let wav = vec![0_u8; 64];
    assert_eq!(
        transcribe(&base, "my-model", wav.clone()).await.unwrap(),
        "heard you"
    );
    let moved = format!("{base}/moved");
    assert_eq!(
        transcribe(&moved, "my-model", wav.clone()).await,
        Err(VoiceError::Failed)
    );
    assert_eq!(
        transcribe("http://93.184.216.34", "my-model", wav).await,
        Err(VoiceError::NotSetUp)
    );
}
