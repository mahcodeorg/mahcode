//! Off-UI-thread chunked attachment uploads (`/api/sessions/{id}/uploads`) matching
//! `frontend/src/session/sendAttachments.ts` and `crates/mahcode-server/src/routes_uploads.rs`.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use serde::{Deserialize, Serialize};

use super::api::Client;
use super::composer_attachments::{AttachmentKind, ComposerAttachment, StoredUpload};

/// Attempts per piece when the connection drops or a 502+ hiccup occurs.
const ATTEMPTS: usize = 3;

/// Source bytes for an upload.
#[derive(Clone, Debug)]
pub enum UploadBytes {
    Path(PathBuf),
    Bytes {
        bytes: Arc<[u8]>,
        mime: Option<String>,
    },
}

impl UploadBytes {
    pub fn from_attachment(a: &ComposerAttachment) -> Self {
        match &a.kind {
            AttachmentKind::Picture { bytes, mime, .. } => Self::Bytes {
                bytes: Arc::clone(bytes),
                mime: Some(mime.clone()),
            },
            AttachmentKind::File {
                path: Some(path), ..
            } => Self::Path(path.clone()),
            AttachmentKind::File {
                bytes: Some(bytes),
                mime,
                ..
            } => Self::Bytes {
                bytes: Arc::clone(bytes),
                mime: Some(mime.clone()),
            },
            AttachmentKind::Preparing
            | AttachmentKind::File {
                path: None,
                bytes: None,
                ..
            } => Self::Bytes {
                bytes: Arc::from([]),
                mime: None,
            },
        }
    }
}

/// Commands sent from the UI thread to the upload worker.
#[derive(Debug)]
pub enum UploadCommand {
    Start {
        session_id: String,
        attachment_id: String,
        name: String,
        source: UploadBytes,
    },
    Cancel {
        session_id: String,
        attachment_id: String,
        upload_id: Option<String>,
    },
    Stop,
}

/// Events delivered from the upload worker back to the UI thread.
#[derive(Clone, Debug, PartialEq)]
pub enum UploadEvent {
    Started {
        session_id: String,
        attachment_id: String,
        upload_id: String,
    },
    Progress {
        session_id: String,
        attachment_id: String,
        progress: f32,
    },
    Done {
        session_id: String,
        attachment_id: String,
        stored: StoredUpload,
    },
    Failed {
        session_id: String,
        attachment_id: String,
        error: String,
    },
}

#[derive(Debug, Deserialize)]
struct UploadStartResponse {
    upload_id: String,
    chunk_size: usize,
}

#[derive(Debug, Deserialize)]
struct UploadPieceResponse {
    received: u64,
    #[serde(default)]
    attachment: Option<AttachmentRecord>,
}

#[derive(Debug, Deserialize)]
struct AttachmentRecord {
    name: String,
    path: String,
    #[serde(default)]
    lines: Vec<String>,
}

#[derive(Debug, Serialize)]
struct StartBody<'a> {
    name: &'a str,
    size: u64,
}

#[derive(Debug, Serialize)]
struct PieceBody<'a> {
    offset: u64,
    data: &'a str,
}

#[derive(Debug, Serialize)]
struct LegacyAttachmentBody<'a> {
    data: &'a str,
    mime_type: &'a str,
}

enum HttpError {
    Transient(String),
    Status { status: u16, message: String },
}

impl HttpError {
    fn message(&self) -> String {
        match self {
            Self::Transient(m) | Self::Status { message: m, .. } => m.clone(),
        }
    }

    fn is_transient(&self) -> bool {
        match self {
            Self::Transient(_) => true,
            Self::Status { status, .. } => *status >= 502,
        }
    }
}

fn parse_error_body(status: u16, body: &str) -> String {
    let value: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    ["message", "error"]
        .iter()
        .find_map(|k| value.get(*k).and_then(serde_json::Value::as_str))
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("The daemon answered {status}"))
}

fn post_json(client: &Client, path: &str, body: &str) -> Result<String, HttpError> {
    let url = format!("{}{path}", client.base());
    let mut resp = client
        .agent
        .post(&url)
        .config()
        .http_status_as_error(false)
        .build()
        .header("content-type", "application/json")
        .send(body)
        .map_err(|e| HttpError::Transient(e.to_string()))?;
    let status = resp.status().as_u16();
    let text = resp.body_mut().read_to_string().unwrap_or_default();
    if (200..300).contains(&status) {
        Ok(text)
    } else {
        Err(HttpError::Status {
            status,
            message: parse_error_body(status, &text),
        })
    }
}

fn put_json(client: &Client, path: &str, body: &str) -> Result<String, HttpError> {
    let url = format!("{}{path}", client.base());
    let mut resp = client
        .agent
        .put(&url)
        .config()
        .http_status_as_error(false)
        .build()
        .header("content-type", "application/json")
        .send(body)
        .map_err(|e| HttpError::Transient(e.to_string()))?;
    let status = resp.status().as_u16();
    let text = resp.body_mut().read_to_string().unwrap_or_default();
    if (200..300).contains(&status) {
        Ok(text)
    } else {
        Err(HttpError::Status {
            status,
            message: parse_error_body(status, &text),
        })
    }
}

fn delete_req(client: &Client, path: &str) {
    let url = format!("{}{path}", client.base());
    let _ = client
        .agent
        .delete(&url)
        .config()
        .http_status_as_error(false)
        .build()
        .call();
}

enum ChunkSource {
    Bytes(Arc<[u8]>),
    File { file: std::fs::File, size: u64 },
}

impl ChunkSource {
    fn open(source: &UploadBytes) -> Result<(Self, u64), String> {
        match source {
            UploadBytes::Bytes { bytes, .. } => {
                Ok((Self::Bytes(Arc::clone(bytes)), bytes.len() as u64))
            }
            UploadBytes::Path(path) => {
                let file =
                    std::fs::File::open(path).map_err(|e| format!("could not read file: {e}"))?;
                let size = file
                    .metadata()
                    .map_err(|e| format!("could not read file: {e}"))?
                    .len();
                Ok((Self::File { file, size }, size))
            }
        }
    }

    fn read_chunk(&mut self, offset: u64, max_len: usize) -> Result<Vec<u8>, String> {
        match self {
            Self::Bytes(bytes) => {
                let start =
                    usize::try_from(offset).map_err(|_| "upload offset out of range".to_owned())?;
                if start > bytes.len() {
                    return Err("upload offset out of range".to_owned());
                }
                let end = start.saturating_add(max_len).min(bytes.len());
                Ok(bytes[start..end].to_vec())
            }
            Self::File { file, size } => {
                if offset > *size {
                    return Err("upload offset out of range".to_owned());
                }
                file.seek(SeekFrom::Start(offset))
                    .map_err(|e| format!("could not read file: {e}"))?;
                let want = usize::try_from((*size - offset).min(max_len as u64)).unwrap_or(max_len);
                let mut buf = vec![0u8; want];
                let mut filled = 0;
                while filled < want {
                    let n = file
                        .read(&mut buf[filled..])
                        .map_err(|e| format!("could not read file: {e}"))?;
                    if n == 0 {
                        break;
                    }
                    filled += n;
                }
                buf.truncate(filled);
                Ok(buf)
            }
        }
    }
}

fn with_retry<T>(
    cancelled: &AtomicBool,
    mut run: impl FnMut() -> Result<T, HttpError>,
) -> Result<T, String> {
    for attempt in 1..=ATTEMPTS {
        if cancelled.load(Ordering::Relaxed) {
            return Err("Upload cancelled".to_owned());
        }
        match run() {
            Ok(v) => return Ok(v),
            Err(err) if err.is_transient() && attempt < ATTEMPTS => {
                std::thread::sleep(Duration::from_millis(500 * attempt as u64));
            }
            Err(err) => return Err(err.message()),
        }
    }
    Err("Upload failed".to_owned())
}

fn upload_one(
    client: &Client,
    session_id: &str,
    attachment_id: &str,
    name: &str,
    source: &UploadBytes,
    cancelled: &AtomicBool,
    deliver: &impl Fn(UploadEvent),
) -> Result<StoredUpload, String> {
    if cancelled.load(Ordering::Relaxed) {
        return Err("Upload cancelled".to_owned());
    }
    let (mut reader, total_size) = ChunkSource::open(source)?;
    let start_path = format!("/api/sessions/{session_id}/uploads");
    let start_body = serde_json::to_string(&StartBody {
        name,
        size: total_size,
    })
    .map_err(|e| e.to_string())?;

    let started: UploadStartResponse = match post_json(client, &start_path, &start_body) {
        Ok(body) => serde_json::from_str(&body)
            .map_err(|e| format!("unexpected upload start response: {e}"))?,
        Err(HttpError::Status {
            status: 404 | 405, ..
        }) => {
            let UploadBytes::Bytes {
                bytes,
                mime: Some(mime),
            } = source
            else {
                return Err("Update mahcode on your computer to attach files.".to_owned());
            };
            let b64 = base64::engine::general_purpose::STANDARD.encode(bytes.as_ref());
            let legacy_body = serde_json::to_string(&LegacyAttachmentBody {
                data: &b64,
                mime_type: mime,
            })
            .map_err(|e| e.to_string())?;
            let resp = post_json(
                client,
                &format!("/api/sessions/{session_id}/attachments"),
                &legacy_body,
            )
            .map_err(|e| e.message())?;
            let record: AttachmentRecord = serde_json::from_str(&resp)
                .map_err(|e| format!("unexpected attachment response: {e}"))?;
            let lines = if record.lines.is_empty() {
                vec![record.path]
            } else {
                record.lines
            };
            return Ok(StoredUpload {
                session_id: session_id.to_owned(),
                name: record.name,
                lines,
            });
        }
        Err(err) => return Err(err.message()),
    };

    let upload_id = started.upload_id;
    deliver(UploadEvent::Started {
        session_id: session_id.to_owned(),
        attachment_id: attachment_id.to_owned(),
        upload_id: upload_id.clone(),
    });

    let chunk_size = started.chunk_size.max(1024);
    let piece_path = format!("/api/sessions/{session_id}/uploads/{upload_id}");
    let mut offset = 0u64;

    loop {
        if cancelled.load(Ordering::Relaxed) {
            delete_req(client, &piece_path);
            return Err("Upload cancelled".to_owned());
        }
        let chunk = reader.read_chunk(offset, chunk_size)?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(&chunk);
        let piece_body =
            serde_json::to_string(&PieceBody { offset, data: &b64 }).map_err(|e| e.to_string())?;

        let resp_res = with_retry(cancelled, || put_json(client, &piece_path, &piece_body));
        let resp = match resp_res {
            Ok(r) => r,
            Err(err) => {
                if cancelled.load(Ordering::Relaxed) {
                    delete_req(client, &piece_path);
                }
                return Err(err);
            }
        };

        let answer: UploadPieceResponse = serde_json::from_str(&resp)
            .map_err(|e| format!("unexpected upload piece response: {e}"))?;
        if let Some(record) = answer.attachment {
            if cancelled.load(Ordering::Relaxed) {
                delete_req(client, &piece_path);
                return Err("Upload cancelled".to_owned());
            }
            let lines = if record.lines.is_empty() {
                vec![record.path]
            } else {
                record.lines
            };
            return Ok(StoredUpload {
                session_id: session_id.to_owned(),
                name: record.name,
                lines,
            });
        }
        if answer.received <= offset {
            return Err("the upload stalled".to_owned());
        }
        if answer.received > total_size {
            return Err("unexpected upload offset from server".to_owned());
        }
        offset = answer.received;
        let progress = if total_size == 0 {
            1.0
        } else {
            (offset as f32 / total_size as f32).clamp(0.0, 1.0)
        };
        deliver(UploadEvent::Progress {
            session_id: session_id.to_owned(),
            attachment_id: attachment_id.to_owned(),
            progress,
        });
    }
}

/// Runs the upload worker loop until [`UploadCommand::Stop`] or channel disconnect.
pub fn run(
    client: Client,
    rx: Receiver<UploadCommand>,
    deliver: impl Fn(UploadEvent) + Send + Sync + 'static,
) {
    let deliver = Arc::new(deliver);
    let active: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>> = Arc::new(Mutex::new(HashMap::new()));

    while let Ok(cmd) = rx.recv() {
        match cmd {
            UploadCommand::Stop => return,
            UploadCommand::Cancel {
                session_id,
                attachment_id,
                upload_id,
            } => {
                if let Some(flag) = active.lock().unwrap().remove(&attachment_id) {
                    flag.store(true, Ordering::Relaxed);
                }
                if let Some(uid) = upload_id {
                    let c = client.clone();
                    std::thread::spawn(move || {
                        delete_req(&c, &format!("/api/sessions/{session_id}/uploads/{uid}"));
                    });
                }
            }
            UploadCommand::Start {
                session_id,
                attachment_id,
                name,
                source,
            } => {
                let flag = Arc::new(AtomicBool::new(false));
                active
                    .lock()
                    .unwrap()
                    .insert(attachment_id.clone(), Arc::clone(&flag));
                let active_c = Arc::clone(&active);
                let c = client.clone();
                let d = Arc::clone(&deliver);
                std::thread::spawn(move || {
                    let result =
                        upload_one(&c, &session_id, &attachment_id, &name, &source, &flag, &*d);
                    {
                        let mut guard = active_c.lock().unwrap();
                        if guard
                            .get(&attachment_id)
                            .is_some_and(|cur| Arc::ptr_eq(cur, &flag))
                        {
                            guard.remove(&attachment_id);
                        }
                    }
                    if flag.load(Ordering::Relaxed) {
                        return;
                    }
                    match result {
                        Ok(stored) => d(UploadEvent::Done {
                            session_id,
                            attachment_id,
                            stored,
                        }),
                        Err(err) => {
                            let msg = if err.contains(&name) {
                                err
                            } else {
                                format!("{name}: {err}")
                            };
                            d(UploadEvent::Failed {
                                session_id,
                                attachment_id,
                                error: msg,
                            });
                        }
                    }
                });
            }
        }
    }
}
