//! A local stand-in for the Bot API. Tests never call the real one.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::sync::Semaphore;

pub(crate) const TOKEN: &str = "123456:SECRET-fake_token_AbCdEf0123456789";
pub(crate) const BOT_USERNAME: &str = "mahcode_test_bot";
/// The second bot of the same server, for personal bots.
pub(crate) const TOKEN2: &str = "654321:SECRET-second_token_ZyXwVu9876543210";
pub(crate) const BOT_USERNAME2: &str = "mahcode_personal_bot";

#[derive(Default)]
pub(crate) struct Recorded {
    pub updates: Vec<Value>,
    next_update_id: i64,
    /// One sequence per chat for both sides, as in Telegram.
    next_message_id: i64,
    /// Accepted `sendMessage` bodies, with the id each got.
    pub bodies: Vec<Value>,
    pub toasts: Vec<String>,
    /// `editMessageText` and `editMessageReplyMarkup` bodies.
    pub edits: Vec<Value>,
    /// Downloadable files by `file_id`.
    pub files: HashMap<String, Vec<u8>>,
    /// Multipart uploads: method and body.
    pub uploads: Vec<(String, String)>,
    /// Everything that arrived, in order: texts, and the upload methods.
    pub log: Vec<String>,
    pub sent: Vec<(i64, String)>,
    pub offsets: Vec<i64>,
    pub calls: Vec<(String, Instant)>,
    /// One-off answers per method, used before `always`.
    pub script: HashMap<String, VecDeque<(u16, Value)>>,
    pub always: HashMap<String, (u16, Value)>,
    /// While set, an accepted `sendMessage` is answered only for a permit.
    pub hold_sends: Option<Arc<Semaphore>>,
}

#[derive(Clone)]
pub(crate) struct FakeTelegram {
    pub url: String,
    pub data: Arc<Mutex<Recorded>>,
    /// What the second bot records.
    second: Arc<Mutex<Recorded>>,
}

/// Both bots' records; an unknown token is counted on the first.
#[derive(Clone)]
struct Bots(Arc<Mutex<Recorded>>, Arc<Mutex<Recorded>>);

impl Bots {
    /// The records and token of the bot named in the path.
    fn of(&self, path: &str) -> (&Arc<Mutex<Recorded>>, &'static str) {
        if path == format!("bot{TOKEN2}") {
            (&self.1, TOKEN2)
        } else {
            (&self.0, TOKEN)
        }
    }
}

async fn file(
    State(bots): State<Bots>,
    Path((bot, _, id)): Path<(String, String, String)>,
) -> (StatusCode, Vec<u8>) {
    let (data, token) = bots.of(&bot);
    let data = data.lock().unwrap();
    match data.files.get(&id) {
        Some(bytes) if bot == format!("bot{token}") => (StatusCode::OK, bytes.clone()),
        _ => (StatusCode::NOT_FOUND, Vec::new()),
    }
}

pub(crate) fn error(code: u16, description: &str) -> (u16, Value) {
    (
        code,
        json!({ "ok": false, "error_code": code, "description": description }),
    )
}

fn user(id: i64) -> Value {
    json!({ "id": id, "is_bot": false, "first_name": format!("User{id}"), "username": format!("user{id}") })
}

async fn method(
    State(bots): State<Bots>,
    Path((bot, method)): Path<(String, String)>,
    raw: axum::body::Bytes,
) -> (StatusCode, Json<Value>) {
    let (data, token) = bots.of(&bot);
    let body: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
    let scripted = {
        let mut data = data.lock().unwrap();
        data.calls.push((method.clone(), Instant::now()));
        data.script
            .get_mut(&method)
            .and_then(VecDeque::pop_front)
            .or_else(|| data.always.get(&method).cloned())
    };
    let reply = |status: u16, value: Value| (StatusCode::from_u16(status).unwrap(), Json(value));
    if let Some((status, value)) = scripted {
        return reply(status, value);
    }
    if bot != format!("bot{token}") {
        let (status, value) = error(401, "Unauthorized");
        return reply(status, value);
    }
    let result = match method.as_str() {
        "getMe" => {
            if token == TOKEN2 {
                json!({ "id": 654321, "is_bot": true, "first_name": "Pal", "username": BOT_USERNAME2 })
            } else {
                json!({ "id": 123456, "is_bot": true, "first_name": "Mahcode", "username": BOT_USERNAME })
            }
        }
        "sendMessage" => {
            let (id, hold) = {
                let mut data = data.lock().unwrap();
                data.log.push(body["text"].as_str().unwrap().to_string());
                data.sent.push((
                    body["chat_id"].as_i64().unwrap(),
                    body["text"].as_str().unwrap().to_string(),
                ));
                data.next_message_id += 1;
                let id = data.next_message_id;
                let mut recorded = body.clone();
                recorded["message_id"] = id.into();
                data.bodies.push(recorded);
                (id, data.hold_sends.clone())
            };
            if let Some(hold) = hold {
                hold.acquire().await.unwrap().forget();
            }
            json!({ "message_id": id })
        }
        "answerCallbackQuery" => {
            let text = body["text"].as_str().unwrap_or_default().to_string();
            data.lock().unwrap().toasts.push(text);
            json!(true)
        }
        "editMessageText" | "editMessageReplyMarkup" => {
            data.lock().unwrap().edits.push(body);
            json!(true)
        }
        "sendPhoto" | "sendDocument" => {
            let mut data = data.lock().unwrap();
            data.next_message_id += 1;
            let id = data.next_message_id;
            data.uploads
                .push((method.clone(), String::from_utf8_lossy(&raw).into_owned()));
            data.log.push(method.clone());
            json!({ "message_id": id })
        }
        "getFile" => {
            let id = body["file_id"].as_str().unwrap().to_string();
            if !data.lock().unwrap().files.contains_key(&id) {
                let (status, value) = error(400, "Bad Request: invalid file_id");
                return reply(status, value);
            }
            json!({ "file_id": id, "file_path": format!("documents/{id}") })
        }
        "getUpdates" => {
            let offset = body["offset"].as_i64().unwrap_or(0);
            let pending = {
                let mut data = data.lock().unwrap();
                data.offsets.push(offset);
                data.updates
                    .iter()
                    .filter(|u| u["update_id"].as_i64().unwrap() >= offset)
                    .cloned()
                    .collect::<Vec<_>>()
            };
            if pending.is_empty() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Value::Array(pending)
        }
        _ => json!(true),
    };
    reply(200, json!({ "ok": true, "result": result }))
}

impl FakeTelegram {
    pub async fn start() -> Self {
        let data = Arc::new(Mutex::new(Recorded::default()));
        let second = Arc::new(Mutex::new(Recorded::default()));
        let router = Router::new()
            .route("/{bot}/{method}", post(method))
            .layer(axum::extract::DefaultBodyLimit::disable())
            .route("/file/{bot}/{folder}/{id}", get(file))
            .with_state(Bots(Arc::clone(&data), Arc::clone(&second)));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, router).await });
        Self {
            url,
            data,
            second,
        }
    }

    /// The same server as seen by the second bot.
    pub fn second(&self) -> Self {
        Self {
            url: self.url.clone(),
            data: self.second.clone(),
            second: self.second.clone(),
        }
    }

    /// Queue a text message from user `from` in a chat of the given type.
    pub fn message(&self, from: i64, kind: &str, text: &str) {
        self.text(from, kind, text, None);
    }

    /// Like [`Self::message`], as a swipe reply to `(message_id, text)`.
    pub fn text(&self, from: i64, kind: &str, text: &str, reply: Option<(i64, &str)>) {
        let mut data = self.data.lock().unwrap();
        data.next_update_id += 1;
        data.next_message_id += 1;
        let chat = if kind == "private" { from } else { -from };
        let mut update = json!({
            "update_id": data.next_update_id,
            "message": {
                "message_id": data.next_message_id,
                "chat": { "id": chat, "type": kind },
                "from": user(from),
                "text": text,
            }
        });
        if let Some((message_id, original)) = reply {
            update["message"]["reply_to_message"] = json!({
                "message_id": message_id,
                "chat": { "id": chat, "type": kind },
                "text": original,
            });
        }
        data.updates.push(update);
    }

    /// Queue a message from `from` in the private chat with the given parts
    /// (`photo`, `document`, `caption`, `voice`, ...).
    pub fn media(&self, from: i64, parts: Value) {
        let mut data = self.data.lock().unwrap();
        data.next_update_id += 1;
        data.next_message_id += 1;
        let mut message = json!({
            "message_id": data.next_message_id,
            "chat": { "id": from, "type": "private" },
            "from": user(from),
        });
        for (key, value) in parts.as_object().unwrap() {
            message[key] = value.clone();
        }
        let update = json!({ "update_id": data.next_update_id, "message": message });
        data.updates.push(update);
    }

    pub fn file_bytes(&self, id: &str, bytes: &[u8]) {
        let mut data = self.data.lock().unwrap();
        data.files.insert(id.into(), bytes.to_vec());
    }

    /// Queue a press of an inline button by `from` in the chat of user `chat`.
    pub fn press(&self, from: i64, chat: i64, data_string: &str) {
        let mut data = self.data.lock().unwrap();
        data.next_update_id += 1;
        let update = json!({
            "update_id": data.next_update_id,
            "callback_query": {
                "id": format!("cb{}", data.next_update_id),
                "from": user(from),
                "message": { "message_id": data.next_message_id, "chat": { "id": chat, "type": "private" } },
                "data": data_string,
            }
        });
        data.updates.push(update);
    }

    /// Callback data of the buttons under the last message that had any.
    pub fn buttons(&self) -> Vec<(String, String)> {
        let data = self.data.lock().unwrap();
        let keyboard = data
            .bodies
            .iter()
            .rev()
            .find_map(|b| b["reply_markup"]["inline_keyboard"].as_array());
        keyboard
            .into_iter()
            .flatten()
            .flat_map(|row| row.as_array().into_iter().flatten())
            .map(|button| {
                let field = |k: &str| button[k].as_str().unwrap().to_string();
                (field("text"), field("callback_data"))
            })
            .collect()
    }

    /// Take messages from now on, but keep the sender waiting for the answer
    /// until the returned gate gets permits.
    pub fn hold_sends(&self) -> Arc<Semaphore> {
        let gate = Arc::new(Semaphore::new(0));
        self.data.lock().unwrap().hold_sends = Some(gate.clone());
        gate
    }

    pub fn sent(&self) -> Vec<(i64, String)> {
        self.data.lock().unwrap().sent.clone()
    }

    pub fn count(&self, method: &str) -> usize {
        let data = self.data.lock().unwrap();
        data.calls.iter().filter(|(m, _)| m == method).count()
    }

    pub fn always(&self, method: &str, answer: (u16, Value)) {
        let mut data = self.data.lock().unwrap();
        data.always.insert(method.into(), answer);
    }

    pub fn once(&self, method: &str, answer: (u16, Value)) {
        let mut data = self.data.lock().unwrap();
        data.script
            .entry(method.into())
            .or_default()
            .push_back(answer);
    }

    /// Wait until every queued update has been confirmed by a later poll.
    pub async fn drained(&self) {
        eventually("updates confirmed", || {
            let data = self.data.lock().unwrap();
            data.offsets
                .last()
                .is_some_and(|o| *o > data.next_update_id)
        })
        .await;
    }
}

pub(crate) async fn eventually(what: &str, mut check: impl FnMut() -> bool) {
    for _ in 0..600 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for {what}");
}
