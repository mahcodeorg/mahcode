//! A local stand-in for the Bot API. Tests never call the real one.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{Value, json};

pub(crate) const TOKEN: &str = "123456:SECRET-fake_token_AbCdEf0123456789";
pub(crate) const BOT_USERNAME: &str = "mahcode_test_bot";

#[derive(Default)]
pub(crate) struct Recorded {
    pub updates: Vec<Value>,
    next_update_id: i64,
    pub sent: Vec<(i64, String)>,
    pub offsets: Vec<i64>,
    pub calls: Vec<(String, Instant)>,
    /// One-off answers per method, used before `always`.
    pub script: HashMap<String, VecDeque<(u16, Value)>>,
    pub always: HashMap<String, (u16, Value)>,
}

#[derive(Clone)]
pub(crate) struct FakeTelegram {
    pub url: String,
    pub data: Arc<Mutex<Recorded>>,
}

pub(crate) fn error(code: u16, description: &str) -> (u16, Value) {
    (
        code,
        json!({ "ok": false, "error_code": code, "description": description }),
    )
}

async fn method(
    State(data): State<Arc<Mutex<Recorded>>>,
    Path((bot, method)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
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
    if bot != format!("bot{TOKEN}") {
        let (status, value) = error(401, "Unauthorized");
        return reply(status, value);
    }
    let result = match method.as_str() {
        "getMe" => {
            json!({ "id": 123456, "is_bot": true, "first_name": "Mahcode", "username": BOT_USERNAME })
        }
        "sendMessage" => {
            let mut data = data.lock().unwrap();
            data.sent.push((
                body["chat_id"].as_i64().unwrap(),
                body["text"].as_str().unwrap().to_string(),
            ));
            json!({ "message_id": data.sent.len() })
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
        let router = Router::new()
            .route("/{bot}/{method}", post(method))
            .with_state(Arc::clone(&data));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, router).await });
        Self { url, data }
    }

    /// Queue a text message from user `from` in a chat of the given type.
    pub fn message(&self, from: i64, kind: &str, text: &str) {
        let mut data = self.data.lock().unwrap();
        data.next_update_id += 1;
        let chat = if kind == "private" { from } else { -from };
        let update = json!({
            "update_id": data.next_update_id,
            "message": {
                "message_id": data.next_update_id,
                "chat": { "id": chat, "type": kind },
                "from": { "id": from, "is_bot": false, "first_name": format!("User{from}"), "username": format!("user{from}") },
                "text": text,
            }
        });
        data.updates.push(update);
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
