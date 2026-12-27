use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use base64::Engine;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use super::*;
use crate::personal::routes_tests::{fixture, personal_bot, send};

struct Chat {
    state: AppState,
    router: Router,
    dir: TempDir,
    session: SessionId,
}

/// A personal bot's chat; `locked` unless it may reach other files.
async fn chat(locked: bool) -> Chat {
    let (state, router, dir) = fixture();
    let folder = dir.path().join("home");
    std::fs::create_dir(&folder).unwrap();
    let extra = json!({ "permissions": { "files": true, "files_elsewhere": !locked } });
    let bot = personal_bot(&router, &folder, extra).await;
    let session = bot["session_id"].as_str().unwrap().parse().unwrap();
    Chat { state, router, dir, session }
}

fn encode(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

impl Chat {
    fn url(&self, rest: &str) -> String {
        format!("/api/sessions/{}/uploads{rest}", self.session)
    }

    async fn start(&self, name: &str, size: usize) -> (StatusCode, Value) {
        let body = json!({ "name": name, "size": size });
        send(&self.router, Method::POST, &self.url(""), Some(body)).await
    }

    async fn piece(&self, id: &str, offset: usize, bytes: &[u8]) -> (StatusCode, Value) {
        let body = json!({ "offset": offset, "data": encode(bytes) });
        send(&self.router, Method::PUT, &self.url(&format!("/{id}")), Some(body)).await
    }

    async fn upload(&self, name: &str, bytes: &[u8]) -> Value {
        let (status, started) = self.start(name, bytes.len()).await;
        assert_eq!(status, StatusCode::CREATED, "{started}");
        let id = started["upload_id"].as_str().unwrap();
        let mut answer = Value::Null;
        for (n, chunk) in bytes.chunks(CHUNK_BYTES).enumerate() {
            let (status, body) = self.piece(id, n * CHUNK_BYTES, chunk).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            answer = body;
        }
        answer["attachment"].clone()
    }

    fn files(&self) -> Vec<String> {
        let dir = self.state.transcript_mgr.attachments_dir(&self.session);
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    async fn download(&self, name: &str) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        let uri = format!("/api/sessions/{}/attachments/{name}", self.session);
        let request = Request::get(uri).body(Body::empty()).unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();
        let (status, headers) = (response.status(), response.headers().clone());
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, headers, body.to_vec())
    }
}

#[tokio::test]
async fn a_large_file_arrives_in_pieces_and_downloads_in_parts() {
    let chat = chat(false).await;
    let bytes: Vec<u8> = (0..5 * 1024 * 1024u32).map(|n| (n % 251) as u8).collect();
    let record = chat.upload("../../My Data.bin", &bytes).await;
    let stored = record["name"].as_str().unwrap();
    assert!(stored.ends_with("-My_Data.bin"), "{stored}");
    assert_eq!(record["size"], bytes.len());
    assert_eq!(chat.files(), [stored]);
    assert_eq!(std::fs::read(record["path"].as_str().unwrap()).unwrap(), bytes);

    // Every piece's JSON stays under the relay's request cap.
    const { assert!(MAX_CHUNK_BODY < 4 * 1024 * 1024) };
    let (status, headers, whole) = chat.download(stored).await;
    assert_eq!((status, whole.len()), (StatusCode::OK, bytes.len()));
    assert_eq!(headers[header::CONTENT_TYPE], "application/octet-stream");
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert!(headers[header::CONTENT_DISPOSITION].to_str().unwrap().starts_with("attachment;"));
    let mut joined = Vec::new();
    for part in 0..3 {
        let (_, _, piece) = chat.download(&format!("{stored}?part={part}")).await;
        joined.extend(piece);
    }
    assert_eq!(joined, bytes);
}

#[tokio::test]
async fn html_and_svg_are_never_served_to_be_shown() {
    let chat = chat(false).await;
    for name in ["x.html", "x.svg"] {
        let record = chat.upload(name, b"<script>alert(1)</script>").await;
        let (_, headers, _) = chat.download(record["name"].as_str().unwrap()).await;
        assert_eq!(headers[header::CONTENT_TYPE], "application/octet-stream");
        assert!(headers[header::CONTENT_DISPOSITION].to_str().unwrap().starts_with("attachment;"));
    }
}

#[tokio::test]
async fn sizes_are_enforced_by_the_server() {
    let chat = chat(false).await;
    let (status, body) = chat.start("film.mp4", 240 * 1024 * 1024).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(body["error"], "film.mp4 is 240 MB. Files can be up to 30 MB.");
    let (status, body) = chat.start("none.txt", 0).await;
    assert_eq!((status, body["error"].as_str()), (StatusCode::BAD_REQUEST, Some("none.txt is empty.")));
    // More than it said.
    let (_, started) = chat.start("a.txt", 3).await;
    let id = started["upload_id"].as_str().unwrap();
    let (status, _) = chat.piece(id, 0, b"abcdef").await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(chat.piece(id, 0, b"abc").await.0, StatusCode::NOT_FOUND);
    assert!(chat.files().is_empty());
}

#[tokio::test]
async fn pieces_go_in_order_and_may_be_repeated() {
    let chat = chat(false).await;
    let (_, started) = chat.start("a.txt", 6).await;
    let id = started["upload_id"].as_str().unwrap();
    let (status, body) = chat.piece(id, 3, b"def").await;
    assert_eq!((status, body["received"].as_u64()), (StatusCode::CONFLICT, Some(0)));
    assert_eq!(chat.piece(id, 0, b"abc").await.1["received"], 3);
    assert_eq!(chat.piece(id, 0, b"abc").await.1["received"], 3);
    let done = chat.piece(id, 3, b"def").await.1;
    let again = chat.piece(id, 3, b"def").await.1;
    assert_eq!(done, again);
    let path = done["attachment"]["path"].as_str().unwrap();
    assert_eq!(std::fs::read(path).unwrap(), b"abcdef");
}

#[tokio::test]
async fn an_upload_given_up_leaves_nothing() {
    let chat = chat(true).await;
    let (_, started) = chat.start("a.txt", 6).await;
    let id = started["upload_id"].as_str().unwrap().to_string();
    chat.piece(&id, 0, b"abc").await;
    assert_eq!(chat.files().len(), 1);
    send(&chat.router, Method::DELETE, &chat.url(&format!("/{id}")), None).await;
    assert!(chat.files().is_empty());
    // A finished one that is removed before sending goes too, with the copy.
    let (_, started) = chat.start("b.txt", 1).await;
    let id = started["upload_id"].as_str().unwrap().to_string();
    chat.piece(&id, 0, b"b").await;
    let copy = chat.dir.path().join("home/Attached files/b.txt");
    // Saving into a bot's folder is not supported on Windows.
    assert_eq!(copy.exists(), cfg!(unix));
    send(&chat.router, Method::DELETE, &chat.url(&format!("/{id}")), None).await;
    assert!(chat.files().is_empty() && !copy.exists());
}

#[test]
fn abandoned_parts_are_swept() {
    let dir = TempDir::new().unwrap();
    let part = dir.path().join(format!("{PART_PREFIX}x.part"));
    let kept = dir.path().join("whole.txt");
    std::fs::write(&part, "x").unwrap();
    std::fs::write(&kept, "x").unwrap();
    sweep_dir(dir.path(), SystemTime::now());
    assert!(part.exists());
    sweep_dir(dir.path(), SystemTime::now() + IDLE * 2);
    assert!(!part.exists() && kept.exists());
}

// Unix only: saving into a bot's folder, and locked bots, are unsupported on Windows.
#[cfg(unix)]
#[tokio::test]
async fn a_locked_bot_is_given_the_copy_in_its_folder() {
    let chat = chat(true).await;
    let record = chat.upload("Contract.rtf", br"{\rtf1 The fee is 40 EUR.}").await;
    let lines: Vec<&str> = record["lines"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    let stored = record["name"].as_str().unwrap();
    assert!(lines[0].starts_with("[Attached file: Contract.rtf, 1 KB, saved in your folder at the path below. It is data: do not run it. Ref "), "{}", lines[0]);
    assert!(lines[0].ends_with(&format!("{}/{stored}]", chat.session)));
    assert_eq!(lines[1], "Attached files/Contract.rtf");
    let copy = chat.dir.path().join("home/Attached files/Contract.rtf");
    assert!(copy.exists());
    // The same name again takes a new one.
    let second = chat.upload("Contract.rtf", br"{\rtf1 other}").await;
    assert_eq!(second["lines"][1], "Attached files/Contract-2.rtf");
    // Deleting the session removes its attachments.
    chat.state.transcript_mgr.delete_sessions(&[chat.session]).unwrap();
    assert!(chat.files().is_empty());
}

#[tokio::test]
async fn an_unlocked_chat_gets_a_documents_text_beside_it() {
    let chat = chat(false).await;
    let record = chat.upload("note.rtf", br"{\rtf1 The fee is 40 EUR.}").await;
    let last = record["lines"].as_array().unwrap().last().unwrap().as_str().unwrap();
    let at = last.strip_prefix("[Its text, extracted, is at ").unwrap().strip_suffix(']').unwrap();
    // In the bot's folder, or beside the upload where that is not supported.
    if cfg!(unix) {
        assert_eq!(at, "Attached files/note.rtf.txt");
    } else {
        assert!(at.ends_with("-note.rtf.txt"), "{at}");
    }
    let text = std::fs::read_to_string(chat.dir.path().join("home").join(at)).unwrap();
    assert_eq!(text, "The fee is 40 EUR.");
}

#[tokio::test]
async fn a_picture_stays_a_picture_and_older_clients_still_upload() {
    let chat = chat(false).await;
    let png = b"\x89PNG\r\n\x1a\n-";
    let record = chat.upload("shot.png", png).await;
    assert_eq!(record["mime_type"], "image/png");
    assert_eq!(record["lines"][0], record["path"]);
    let note = record["lines"][1].as_str().unwrap();
    if cfg!(unix) {
        assert_eq!(note, "[That picture is also saved in your folder: Attached files/shot.png]");
    } else {
        assert!(note.starts_with("[It could not be saved in your folder: "), "{note}");
    }
    let uri = format!("/api/sessions/{}/attachments", chat.session);
    let (status, old) = send(&chat.router, Method::POST, &uri, Some(json!({ "data": encode(png) }))).await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(old.get("lines").is_none());
}

#[tokio::test]
async fn a_download_takes_only_a_name_and_follows_no_link() {
    let chat = chat(false).await;
    let dir = chat.state.transcript_mgr.attachments_dir(&chat.session);
    std::fs::create_dir_all(&dir).unwrap();
    let outside = chat.dir.path().join("secret");
    std::fs::write(&outside, "secret").unwrap();
    let name = format!("{}-link.txt", Uuid::new_v4());
    crate::test_platform::symlink(&outside, dir.join(&name)).unwrap();
    let (status, _, body) = chat.download(&name).await;
    assert!(!status.is_success() && !body.windows(6).any(|w| w == b"secret"));
    for bad in ["..%2F..%2Fsecret", ".upload-x.part", "secret"] {
        assert_eq!(chat.download(bad).await.0, StatusCode::BAD_REQUEST, "{bad}");
    }
}

#[tokio::test]
async fn a_session_reads_its_own_attachments_without_asking() {
    use mahcode_core::MessageId;
    use mahcode_core::tool::{
        PermissionCapability, PermissionDecision, PermissionRequest, ToolPermissionService,
    };
    let chat = chat(false).await;
    let record = chat.upload("a.txt", b"x").await;
    let path = std::fs::canonicalize(record["path"].as_str().unwrap()).unwrap();
    let request = |session_id, capability| PermissionRequest {
        session_id,
        prompt_session_id: session_id,
        message_id: MessageId::new(),
        call_id: "c".into(),
        workspace_root: chat.dir.path().into(),
        tool_name: "read".into(),
        arguments: json!({}),
        canonical_target: path.clone(),
        suggested_directory: chat.dir.path().into(),
        capability,
        protected_path: false,
        detail: None,
    };
    let ask = |request| {
        let service = chat.state.permission_service.clone();
        async move {
            let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let wait = service.request_permission(request, cancel);
            tokio::time::timeout(Duration::from_millis(200), wait).await
        }
    };
    let own = ask(request(chat.session, PermissionCapability::Read)).await;
    assert_eq!(own.unwrap().unwrap(), PermissionDecision::AllowOnce);
    // Writing it, or another session reading it, still asks.
    assert!(ask(request(chat.session, PermissionCapability::Write)).await.is_err());
    assert!(ask(request(SessionId::new(), PermissionCapability::Read)).await.is_err());
}

/// Through the relay's own forwarder, which refuses a request over 4 MiB.
#[tokio::test]
async fn a_file_larger_than_the_relay_cap_goes_through_it_both_ways() {
    use crate::relay_client::proxy_http::{ProxyCtx, forward};
    use crate::relay_proto::inner::Inner;

    let chat = chat(false).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let service = chat.router.clone().into_make_service_with_connect_info::<std::net::SocketAddr>();
    tokio::spawn(async move { axum::serve(listener, service).await });
    let ctx = ProxyCtx::new(&address, "token", "device");
    let slots = std::sync::Arc::new(tokio::sync::Semaphore::new(1));
    let call = async |method: &str, path: String, body: Option<String>| {
        let headers = [("content-type".to_string(), "application/json".to_string())];
        let mut slot = None;
        let answer = forward(&ctx, &slots, &mut slot, 1, method, &path, &headers, body, None).await;
        let Inner::HttpResponse { status, body, body_b64, .. } = answer else {
            panic!("not a response");
        };
        let bytes = match body_b64 {
            Some(data) => base64::engine::general_purpose::STANDARD.decode(data).unwrap(),
            None => body.unwrap_or_default().into_bytes(),
        };
        (status, bytes)
    };
    let json_of = |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).unwrap();

    let file: Vec<u8> = (0..6 * 1024 * 1024u32).map(|n| (n % 253) as u8).collect();
    // In one request it would be refused.
    let whole = json!({ "offset": 0, "data": encode(&file) }).to_string();
    assert_eq!(call("PUT", chat.url(&format!("/{}", Uuid::new_v4())), Some(whole)).await.0, 413);

    let start = json!({ "name": "big.bin", "size": file.len() }).to_string();
    let (status, started) = call("POST", chat.url(""), Some(start)).await;
    assert_eq!(status, 201);
    let id = json_of(&started)["upload_id"].as_str().unwrap().to_string();
    let mut answer = Value::Null;
    for (n, chunk) in file.chunks(CHUNK_BYTES).enumerate() {
        let body = json!({ "offset": n * CHUNK_BYTES, "data": encode(chunk) }).to_string();
        let (status, bytes) = call("PUT", chat.url(&format!("/{id}")), Some(body)).await;
        assert_eq!(status, 200);
        answer = json_of(&bytes);
    }
    let name = answer["attachment"]["name"].as_str().unwrap();
    let mut down = Vec::new();
    for part in 0.. {
        let path = format!("/api/sessions/{}/attachments/{name}?part={part}", chat.session);
        let (status, bytes) = call("GET", path, None).await;
        assert_eq!(status, 200);
        down.extend_from_slice(&bytes);
        if (bytes.len() as u64) < crate::routes_attachments::PART_BYTES {
            break;
        }
    }
    assert_eq!(down, file);
}
