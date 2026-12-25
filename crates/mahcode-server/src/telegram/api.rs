//! Minimal Telegram Bot API client over `reqwest`.
//!
//! The bot token is part of every request URL, so no `reqwest` error or URL
//! may leave this module: errors drop their URL and are scrubbed of the token.

use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// Public Bot API endpoint.
pub(crate) const DEFAULT_BASE_URL: &str = "https://api.telegram.org";

/// Failures of a Bot API call. No variant ever carries the token or URL.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ApiError {
    /// 401/404: the token is wrong or revoked.
    #[error("Telegram rejected the bot token")]
    Unauthorized,
    /// 409 because another program calls `getUpdates` with this token.
    #[error("another program is already receiving this bot's messages")]
    OtherPoller,
    /// 409 because a webhook is set.
    #[error("a webhook is set for this bot")]
    Webhook,
    /// 403: the user blocked the bot (or never started it).
    #[error("the bot is blocked by this account")]
    Blocked,
    /// 429 with the number of seconds to wait.
    #[error("Telegram asked to wait {0} seconds")]
    RateLimited(u64),
    /// 400 because Telegram could not parse the formatting.
    #[error("Telegram could not read the message formatting")]
    BadFormatting,
    /// The connection was never made, so nothing was delivered.
    #[error("could not reach Telegram")]
    Unreachable,
    /// Anything else: network trouble, 5xx, unexpected body.
    #[error("{0}")]
    Failed(String),
}

#[derive(Deserialize)]
struct Envelope {
    ok: bool,
    #[serde(default)]
    result: Value,
    #[serde(default)]
    error_code: Option<u16>,
    #[serde(default)]
    description: String,
    #[serde(default)]
    parameters: Option<Parameters>,
}

#[derive(Deserialize)]
struct Parameters {
    #[serde(default)]
    retry_after: Option<u64>,
}

/// A Telegram user or bot.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct User {
    pub id: i64,
    #[serde(default)]
    pub is_bot: bool,
    #[serde(default)]
    pub first_name: String,
    #[serde(default)]
    pub last_name: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
}

impl User {
    pub fn display_name(&self) -> String {
        match &self.last_name {
            Some(last) => format!("{} {last}", self.first_name),
            None => self.first_name.clone(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct Chat {
    pub id: i64,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Message {
    #[serde(default)]
    pub message_id: i64,
    pub chat: Chat,
    #[serde(default)]
    pub from: Option<User>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub reply_to_message: Option<Box<Message>>,
    #[serde(default)]
    pub caption: Option<String>,
    /// Shared by the messages of one album.
    #[serde(default)]
    pub media_group_id: Option<String>,
    /// The sizes of one photo, smallest first.
    #[serde(default)]
    pub photo: Option<Vec<FileInfo>>,
    #[serde(default)]
    pub document: Option<FileInfo>,
    #[serde(default)]
    pub voice: Option<VoiceNote>,
    #[serde(default)]
    pub video_note: Option<Present>,
    #[serde(default)]
    pub audio: Option<Present>,
    #[serde(default)]
    pub video: Option<Present>,
    /// Sent together with `document`.
    #[serde(default)]
    pub animation: Option<Present>,
    #[serde(default)]
    pub sticker: Option<Present>,
    #[serde(default)]
    pub location: Option<Present>,
    #[serde(default)]
    pub contact: Option<Present>,
}

/// A part of a message of which only the presence matters.
#[derive(Debug, Deserialize)]
pub(crate) struct Present {}

/// A recorded voice message (Ogg/Opus).
#[derive(Debug, Deserialize)]
pub(crate) struct VoiceNote {
    pub file_id: String,
    /// Seconds, as the sender's app says.
    #[serde(default)]
    pub duration: u32,
    #[serde(default)]
    pub file_size: Option<u64>,
}

/// A photo size or document that can be downloaded.
#[derive(Debug, Deserialize)]
pub(crate) struct FileInfo {
    pub file_id: String,
    #[serde(default)]
    pub file_size: Option<u64>,
    #[serde(default)]
    pub file_name: Option<String>,
}

/// A press of an inline button.
#[derive(Debug, Deserialize)]
pub(crate) struct CallbackQuery {
    pub id: String,
    pub from: User,
    #[serde(default)]
    pub message: Option<Message>,
    #[serde(default)]
    pub data: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Update {
    pub update_id: i64,
    #[serde(default)]
    pub message: Option<Message>,
    #[serde(default)]
    pub callback_query: Option<CallbackQuery>,
}

/// One inline button: label and callback data.
#[derive(Clone, Debug)]
pub(crate) struct Button {
    pub text: String,
    pub data: String,
}

fn keyboard(rows: &[Vec<Button>]) -> Value {
    let rows: Vec<Vec<Value>> = rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|b| json!({ "text": b.text, "callback_data": b.data }))
                .collect()
        })
        .collect();
    json!({ "inline_keyboard": rows })
}

/// Client bound to one token.
#[derive(Clone)]
pub(crate) struct TelegramApi {
    http: reqwest::Client,
    base: String,
    token: String,
}

impl std::fmt::Debug for TelegramApi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TelegramApi").finish_non_exhaustive()
    }
}

/// `<digits>:<base64url-ish>`, which also keeps the token from altering the URL path.
pub(crate) fn is_plausible_token(token: &str) -> bool {
    token.len() <= 256
        && token.split_once(':').is_some_and(|(id, secret)| {
            !id.is_empty()
                && id.bytes().all(|b| b.is_ascii_digit())
                && !secret.is_empty()
                && secret
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

impl TelegramApi {
    pub fn new(base: &str, token: String) -> Result<Self, ApiError> {
        // Redirects and referers could forward the token-bearing URL.
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .referer(false)
            .connect_timeout(Duration::from_secs(15))
            .build()
            .map_err(|_| ApiError::Failed("could not create the HTTP client".into()))?;
        Ok(Self {
            http,
            base: base.trim_end_matches('/').to_string(),
            token,
        })
    }

    fn scrub(&self, text: &str) -> String {
        text.replace(&self.token, "[token]")
    }

    fn network_error(&self, error: reqwest::Error) -> ApiError {
        let error = error.without_url();
        tracing::debug!(error = %self.scrub(&error.to_string()), "telegram: request failed");
        if error.is_connect() {
            return ApiError::Unreachable;
        }
        let what = if error.is_timeout() {
            "Telegram did not answer in time"
        } else {
            "the connection to Telegram failed"
        };
        ApiError::Failed(what.into())
    }

    async fn call<T: DeserializeOwned>(
        &self,
        method: &str,
        body: Value,
        timeout: Duration,
    ) -> Result<T, ApiError> {
        let request = self.post(method, timeout).json(&body);
        self.receive(request).await
    }

    fn post(&self, method: &str, timeout: Duration) -> reqwest::RequestBuilder {
        self.http
            .post(format!("{}/bot{}/{method}", self.base, self.token))
            .timeout(timeout)
    }

    async fn receive<T: DeserializeOwned>(
        &self,
        request: reqwest::RequestBuilder,
    ) -> Result<T, ApiError> {
        let response = request
            .send()
            .await
            .map_err(|error| self.network_error(error))?;
        let status = response.status().as_u16();
        let bytes = response
            .bytes()
            .await
            .map_err(|error| self.network_error(error))?;
        let Ok(envelope) = serde_json::from_slice::<Envelope>(&bytes) else {
            return Err(match status {
                401 | 404 => ApiError::Unauthorized,
                _ => ApiError::Failed(format!("Telegram answered with HTTP {status}")),
            });
        };
        if envelope.ok {
            return serde_json::from_value(envelope.result)
                .map_err(|_| ApiError::Failed("Telegram sent an unexpected answer".into()));
        }
        Err(match envelope.error_code.unwrap_or(status) {
            401 | 404 => ApiError::Unauthorized,
            403 => ApiError::Blocked,
            409 if envelope.description.contains("webhook") => ApiError::Webhook,
            409 => ApiError::OtherPoller,
            429 => {
                ApiError::RateLimited(envelope.parameters.and_then(|p| p.retry_after).unwrap_or(5))
            }
            400 if envelope.description.contains("parse entities") => ApiError::BadFormatting,
            code => ApiError::Failed(format!(
                "Telegram error {code}: {}",
                self.scrub(&envelope.description)
            )),
        })
    }

    pub async fn get_me(&self) -> Result<User, ApiError> {
        self.call("getMe", json!({}), Duration::from_secs(20)).await
    }

    /// Long poll for `timeout_secs`; `offset` confirms every earlier update.
    pub async fn get_updates(
        &self,
        offset: i64,
        timeout_secs: u64,
    ) -> Result<Vec<Update>, ApiError> {
        let mut body =
            json!({ "timeout": timeout_secs, "allowed_updates": ["message", "callback_query"] });
        if offset > 0 {
            body["offset"] = offset.into();
        }
        self.call("getUpdates", body, Duration::from_secs(timeout_secs + 20))
            .await
    }

    /// Send plain text; returns the id of the sent message.
    pub async fn send_message(&self, chat_id: i64, text: &str) -> Result<i64, ApiError> {
        self.send(json!({ "chat_id": chat_id, "text": text })).await
    }

    /// Send text in Telegram's HTML formatting.
    pub async fn send_html(&self, chat_id: i64, html: &str) -> Result<i64, ApiError> {
        self.send(json!({ "chat_id": chat_id, "text": html, "parse_mode": "HTML" }))
            .await
    }

    /// Send plain text with one inline button per row.
    pub async fn send_buttons(
        &self,
        chat_id: i64,
        text: &str,
        buttons: &[Button],
    ) -> Result<i64, ApiError> {
        let rows: Vec<Value> = buttons
            .iter()
            .map(|b| json!([{ "text": b.text, "callback_data": b.data }]))
            .collect();
        self.send(json!({
            "chat_id": chat_id,
            "text": text,
            "reply_markup": { "inline_keyboard": rows },
        }))
        .await
    }

    /// Send HTML with a keyboard of inline buttons (none for no rows).
    pub async fn send_keyboard(
        &self,
        chat_id: i64,
        html: &str,
        rows: &[Vec<Button>],
    ) -> Result<i64, ApiError> {
        let mut body = json!({ "chat_id": chat_id, "text": html, "parse_mode": "HTML" });
        if !rows.is_empty() {
            body["reply_markup"] = keyboard(rows);
        }
        self.send(body).await
    }

    /// Replace a message's text; its buttons are removed.
    pub async fn edit_text(
        &self,
        chat_id: i64,
        message_id: i64,
        html: &str,
    ) -> Result<(), ApiError> {
        self.simple(
            "editMessageText",
            json!({ "chat_id": chat_id, "message_id": message_id, "text": html, "parse_mode": "HTML" }),
        )
        .await
    }

    /// Replace a message's buttons; no rows removes them.
    pub async fn edit_keyboard(
        &self,
        chat_id: i64,
        message_id: i64,
        rows: &[Vec<Button>],
    ) -> Result<(), ApiError> {
        self.simple(
            "editMessageReplyMarkup",
            json!({ "chat_id": chat_id, "message_id": message_id, "reply_markup": keyboard(rows) }),
        )
        .await
    }

    /// Upload a file as a photo or a document, captioned in HTML. `name`
    /// must not hold quotes or line breaks. Returns the message id.
    pub async fn send_file(
        &self,
        chat_id: i64,
        photo: bool,
        name: &str,
        bytes: &[u8],
        caption: &str,
    ) -> Result<i64, ApiError> {
        let (method, field) = if photo {
            ("sendPhoto", "photo")
        } else {
            ("sendDocument", "document")
        };
        let mut random = [0_u8; 16];
        getrandom::getrandom(&mut random)
            .map_err(|_| ApiError::Failed("could not prepare the upload".into()))?;
        let boundary = format!("mahcode{}", crate::relay_proto::ids::b64url(&random));
        let mut body = Vec::with_capacity(bytes.len() + 1024);
        for (key, value) in [
            ("chat_id", chat_id.to_string()),
            ("caption", caption.to_string()),
            ("parse_mode", "HTML".to_string()),
        ] {
            body.extend_from_slice(
                format!(
                    "--{boundary}\r\nContent-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}\r\n"
                )
                .as_bytes(),
            );
        }
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let request = self
            .post(method, Duration::from_secs(300))
            .header(
                reqwest::header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(body);
        #[derive(Deserialize)]
        struct Sent {
            message_id: i64,
        }
        let sent: Sent = self.receive(request).await?;
        Ok(sent.message_id)
    }

    /// Have Telegram fetch `url` itself and send it as a photo or a document,
    /// captioned in HTML.
    pub async fn send_url(
        &self,
        chat_id: i64,
        photo: bool,
        url: &str,
        caption: &str,
    ) -> Result<i64, ApiError> {
        let (method, field) = if photo {
            ("sendPhoto", "photo")
        } else {
            ("sendDocument", "document")
        };
        let mut body = json!({ "chat_id": chat_id, "caption": caption, "parse_mode": "HTML" });
        body[field] = url.into();
        #[derive(Deserialize)]
        struct Sent {
            message_id: i64,
        }
        let sent: Sent = self.call(method, body, Duration::from_secs(60)).await?;
        Ok(sent.message_id)
    }

    /// The bytes of the file `file_id`, at most `limit` of them.
    pub async fn download(&self, file_id: &str, limit: u64) -> Result<Vec<u8>, ApiError> {
        #[derive(Deserialize)]
        struct File {
            file_path: String,
        }
        let file: File = self
            .call(
                "getFile",
                json!({ "file_id": file_id }),
                Duration::from_secs(20),
            )
            .await?;
        let path = file.file_path;
        // It becomes part of the URL, next to the token.
        let plain = !path.starts_with('/')
            && !path.contains("..")
            && path
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c));
        if !plain {
            return Err(ApiError::Failed(
                "Telegram sent an unexpected file path".into(),
            ));
        }
        let mut response = self
            .http
            .get(format!("{}/file/bot{}/{path}", self.base, self.token))
            .timeout(Duration::from_secs(120))
            .send()
            .await
            .map_err(|error| self.network_error(error))?;
        if !response.status().is_success() {
            let status = response.status().as_u16();
            return Err(ApiError::Failed(format!(
                "Telegram answered with HTTP {status}"
            )));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| self.network_error(error))?
        {
            if (bytes.len() + chunk.len()) as u64 > limit {
                return Err(ApiError::Failed("the file is too large".into()));
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }

    async fn send(&self, body: Value) -> Result<i64, ApiError> {
        #[derive(Deserialize)]
        struct Sent {
            message_id: i64,
        }
        let sent: Sent = self
            .call("sendMessage", body, Duration::from_secs(20))
            .await?;
        Ok(sent.message_id)
    }

    async fn simple(&self, method: &str, body: Value) -> Result<(), ApiError> {
        self.call::<Value>(method, body, Duration::from_secs(10))
            .await
            .map(|_| ())
    }

    /// Stop the button's spinner, optionally with a short notice.
    pub async fn answer_callback(&self, id: &str, text: &str) -> Result<(), ApiError> {
        self.simple(
            "answerCallbackQuery",
            json!({ "callback_query_id": id, "text": text }),
        )
        .await
    }

    pub async fn send_typing(&self, chat_id: i64) -> Result<(), ApiError> {
        self.simple(
            "sendChatAction",
            json!({ "chat_id": chat_id, "action": "typing" }),
        )
        .await
    }

    /// Register the command menu; `choosing` adds `/bots`, for a chat with
    /// several bots.
    pub async fn set_commands(&self, choosing: bool) -> Result<(), ApiError> {
        let mut commands = vec![
            json!({ "command": "stop", "description": "Stop what the bot is doing" }),
            json!({ "command": "help", "description": "How this works" }),
        ];
        if choosing {
            commands = vec![
                json!({ "command": "bots", "description": "Choose which bot to talk to" }),
                json!({ "command": "stop", "description": "Stop the current bot's running turn" }),
                json!({ "command": "help", "description": "How this works" }),
            ];
        }
        self.simple("setMyCommands", json!({ "commands": commands }))
            .await
    }
}
