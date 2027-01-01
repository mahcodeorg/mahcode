//! HTTP access to the daemon's chats: reads, and marking a chat as read. The few actions of
//! the bot overview are in [`super::overview::api`].

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use super::app_prefs::HealthInfo;
use super::auth::AuthGate;
use super::overview::types::UtilityModels;
use super::servers::{self, Token};
use super::sidebar::order::{PendingMove, replay_moves};
use super::sidebar::types::UiState;
use super::types::{
    AccessRequest, Bot, Engine, Message, Model, Page, PermissionInfo, SwitchPreview,
};
use super::wire::BackgroundProcessWire;

/// Patch body for `PUT /api/utility-models`.
/// Outer `Option` = whether to include the field; inner `Option` = `null` to clear.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct UtilityModelsPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub general: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub private: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_project_bots: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_personal_bots: Option<String>,
}

pub fn parse_utility_models(body: &str) -> Result<UtilityModels, String> {
    serde_json::from_str(body).map_err(|e| format!("unexpected utility models response: {e}"))
}

pub fn parse_utility_concurrency(body: &str) -> Result<u32, String> {
    #[derive(serde::Deserialize)]
    struct Concurrency {
        limit: u32,
    }
    serde_json::from_str::<Concurrency>(body)
        .map(|c| c.limit)
        .map_err(|e| format!("unexpected utility concurrency response: {e}"))
}

/// Body for `POST /api/bots/{id}/fork` (`ForkBotRequest` / `CreatePersonalBotRequest`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct ForkBotRequest {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compactor_model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_compact_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_compact_on_idle: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quota_resume_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub utility: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub belongs_to: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permissions: Option<BTreeMap<String, bool>>,
}

/// Maximum retry attempts on `revision_conflict` when saving `bot_order` (`useUiStateSync.ts`).
pub const ORDER_WRITE_ATTEMPTS: usize = 5;

/// How many messages one page asks for.
pub const PAGE_SIZE: usize = 60;

pub fn parse_bots(body: &str) -> Result<Vec<Bot>, String> {
    serde_json::from_str(body).map_err(|e| format!("unexpected bots response: {e}"))
}

pub fn parse_health(body: &str) -> Result<HealthInfo, String> {
    serde_json::from_str(body).map_err(|e| format!("unexpected health response: {e}"))
}

pub fn parse_messages(body: &str) -> Result<Vec<Message>, String> {
    let mut messages: Vec<Message> =
        serde_json::from_str(body).map_err(|e| format!("unexpected messages response: {e}"))?;
    for message in &mut messages {
        for call in &mut message.tool_calls {
            if let Some(id) = call
                .id
                .strip_prefix(message.id.as_str())
                .and_then(|suffix| suffix.strip_prefix(':'))
            {
                call.id = id.to_owned();
            }
        }
    }
    Ok(messages)
}

pub fn parse_processes(body: &str) -> Result<Vec<BackgroundProcessWire>, String> {
    serde_json::from_str(body).map_err(|e| format!("unexpected processes response: {e}"))
}

pub fn parse_access(body: &str) -> Result<Vec<AccessRequest>, String> {
    #[derive(serde::Deserialize)]
    struct Access {
        #[serde(default)]
        requests: Vec<AccessRequest>,
    }
    serde_json::from_str::<Access>(body)
        .map(|a| a.requests)
        .map_err(|e| format!("unexpected access response: {e}"))
}

pub fn parse_bot_order(body: &str) -> Result<Vec<String>, String> {
    Ok(parse_ui_state(body)?.bot_order)
}

pub fn parse_ui_state(body: &str) -> Result<UiState, String> {
    serde_json::from_str::<UiState>(body).map_err(|e| format!("unexpected UI state response: {e}"))
}

pub(crate) fn error_message(status: u16, body: &str) -> String {
    let value: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    ["message", "error"]
        .iter()
        .find_map(|k| value.get(*k).and_then(serde_json::Value::as_str))
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("The daemon answered {status}"))
}

pub fn parse_permissions(body: &str) -> Result<Vec<PermissionInfo>, String> {
    serde_json::from_str(body).map_err(|e| format!("unexpected permissions response: {e}"))
}

pub fn parse_favorites(body: &str) -> Result<Vec<String>, String> {
    #[derive(serde::Deserialize)]
    struct Favorites {
        #[serde(default)]
        models: Vec<String>,
    }
    serde_json::from_str::<Favorites>(body)
        .map(|f| f.models)
        .map_err(|e| format!("unexpected favorites response: {e}"))
}

pub fn parse_engines(body: &str) -> Result<Vec<Engine>, String> {
    #[derive(serde::Deserialize)]
    struct Engines {
        #[serde(default)]
        engines: Vec<Engine>,
    }
    serde_json::from_str::<Engines>(body)
        .map(|e| e.engines)
        .map_err(|e| format!("unexpected engines response: {e}"))
}

/// `value` as one query parameter or path segment.
pub(crate) fn query(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Path for a sent attachment picture or file: `/api/sessions/{id}/attachments/{name}`.
pub fn attachment_path(session_id: &str, name: &str) -> String {
    format!(
        "/api/sessions/{}/attachments/{}",
        query(session_id),
        query(name)
    )
}

/// Path for a local image file referenced by a message: `/api/sessions/{id}/image?path=...`.
pub fn image_path(session_id: &str, abs_path: &str) -> String {
    format!(
        "/api/sessions/{}/image?path={}",
        query(session_id),
        query(abs_path)
    )
}

pub fn parse_models(body: &str) -> Result<Vec<Model>, String> {
    serde_json::from_str(body).map_err(|e| format!("unexpected models response: {e}"))
}

/// Path and query of one history page; `before` is the oldest message already held.
pub fn messages_path(session_id: &str, before: Option<&str>) -> String {
    let mut path = format!("/api/sessions/{session_id}/messages?limit={PAGE_SIZE}");
    if let Some(before) = before {
        path.push_str("&before=");
        path.push_str(before);
    }
    path
}

#[derive(Clone)]
pub struct Client {
    pub(crate) base: String,
    pub(crate) agent: ureq::Agent,
    token: Option<Token>,
    auth_gate: Arc<AuthGate>,
    relay_channel: Option<Arc<super::relay::RelayChannel>>,
    is_relay: bool,
}

#[derive(Debug)]
struct AuthBlocked(String);

impl fmt::Display for AuthBlocked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for AuthBlocked {}

/// Strips `ureq`'s `"other: "` wrapper around [`AuthBlocked`] messages.
pub(crate) fn format_ureq_error(error: ureq::Error) -> String {
    match error {
        ureq::Error::Other(inner) => inner.to_string(),
        other => other.to_string(),
    }
}

struct AuthGateMiddleware(Arc<AuthGate>);

impl ureq::middleware::Middleware for AuthGateMiddleware {
    fn handle(
        &self,
        request: ureq::http::Request<ureq::SendBody>,
        next: ureq::middleware::MiddlewareNext,
    ) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        let permit = self
            .0
            .enter()
            .map_err(|msg| ureq::Error::Other(Box::new(AuthBlocked(msg))))?;
        match next.handle(request) {
            Ok(response) => {
                let status = response.status().as_u16();
                let retry_after = response
                    .headers()
                    .get(ureq::http::header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok());
                permit.report_status(status, retry_after);
                Ok(response)
            }
            Err(error) => {
                permit.report_connection_error();
                Err(error)
            }
        }
    }
}

struct BearerAuth {
    scheme: String,
    host: String,
    port: u16,
    header_value: String,
}

impl BearerAuth {
    fn new(base: &str, token: &Token) -> Option<Self> {
        if !servers::can_send_token(base) {
            return None;
        }
        let uri = base.parse::<ureq::http::Uri>().ok()?;
        let scheme = uri.scheme_str()?.to_ascii_lowercase();
        let host = uri.host()?.to_ascii_lowercase();
        let port = uri.port_u16().unwrap_or(match scheme.as_str() {
            "https" => 443,
            _ => 80,
        });
        let trimmed = token.expose().trim();
        if trimmed.is_empty() {
            return None;
        }
        Some(Self {
            scheme,
            host,
            port,
            header_value: format!("Bearer {trimmed}"),
        })
    }

    fn matches_origin(&self, uri: &ureq::http::Uri) -> bool {
        let Some(scheme) = uri.scheme_str() else {
            return false;
        };
        let Some(host) = uri.host() else {
            return false;
        };
        if !scheme.eq_ignore_ascii_case(&self.scheme) || !host.eq_ignore_ascii_case(&self.host) {
            return false;
        }
        let port = uri.port_u16().unwrap_or(match self.scheme.as_str() {
            "https" => 443,
            _ => 80,
        });
        port == self.port
    }
}

impl ureq::middleware::Middleware for BearerAuth {
    fn handle(
        &self,
        mut request: ureq::http::Request<ureq::SendBody>,
        next: ureq::middleware::MiddlewareNext,
    ) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        if self.matches_origin(request.uri())
            && servers::can_send_token(&request.uri().to_string())
            && let Ok(val) = ureq::http::HeaderValue::from_str(&self.header_value)
        {
            request
                .headers_mut()
                .insert(ureq::http::header::AUTHORIZATION, val);
        }
        next.handle(request)
    }
}

impl Client {
    pub fn new(base: &str) -> Client {
        Self::with_token(base, None)
    }

    pub fn with_token(base: &str, token: Option<Token>) -> Client {
        Self::with_token_and_gate(base, token, Arc::new(AuthGate::new()))
    }

    pub fn with_token_and_gate(
        base: &str,
        token: Option<Token>,
        auth_gate: Arc<AuthGate>,
    ) -> Client {
        let base = base.trim_end_matches('/').to_owned();
        let auth = token.as_ref().and_then(|t| BearerAuth::new(&base, t));
        let mut builder = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(4)))
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .redirect_auth_headers(ureq::config::RedirectAuthHeaders::Never)
            .middleware(AuthGateMiddleware(Arc::clone(&auth_gate)));
        if let Some(auth) = auth {
            builder = builder.middleware(auth);
        }
        let agent = builder.build().into();
        Client {
            base,
            agent,
            token,
            auth_gate,
            relay_channel: None,
            is_relay: false,
        }
    }

    /// Creates a client whose every request travels through `channel`.
    /// Never attaches `Authorization` or `AuthGateMiddleware`.
    pub fn through_relay(
        base: &str,
        channel: Arc<super::relay::RelayChannel>,
        auth_gate: Arc<AuthGate>,
    ) -> Client {
        let base = base.trim_end_matches('/').to_owned();
        let transport = super::relay::RelayTransport::new(
            base.clone(),
            Arc::clone(&channel),
            Arc::clone(&auth_gate),
        );
        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(4)))
            .http_status_as_error(false)
            .redirect_auth_headers(ureq::config::RedirectAuthHeaders::Never)
            .middleware(transport)
            .build()
            .into();
        Client {
            base,
            agent,
            token: None,
            auth_gate,
            relay_channel: Some(channel),
            is_relay: true,
        }
    }

    /// Creates a relay client that never connects over HTTP (used while secrets are loading or
    /// unreadable). Every request waits on `auth_gate` and returns its error when rejected/closed.
    pub fn relay_held(base: &str, auth_gate: Arc<AuthGate>) -> Client {
        let base = base.trim_end_matches('/').to_owned();
        let transport = super::relay::HeldRelayTransport::new(Arc::clone(&auth_gate));
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .middleware(transport)
            .build()
            .into();
        Client {
            base,
            agent,
            token: None,
            auth_gate,
            relay_channel: None,
            is_relay: true,
        }
    }

    /// The client for `server` with `token`. Without the token it needs, nothing goes out:
    /// the daemon would count the request as a failed login.
    pub fn for_server(server: &servers::Server, token: Option<&Token>) -> Client {
        if server.is_relay() {
            let base = &server.base_url;
            let Some(token) = token else {
                let gate = Arc::new(AuthGate::held_for_relay());
                return Client::relay_held(base, gate);
            };
            let (Some(info), Ok(secrets)) = (
                server.relay_info(),
                super::relay::RelaySecrets::from_token(token),
            ) else {
                let gate = Arc::new(AuthGate::for_relay());
                gate.reject();
                return Client::relay_held(base, gate);
            };
            let gate = Arc::new(AuthGate::for_relay());
            let channel = super::relay::RelayChannel::start(info, secrets, Arc::clone(&gate), None);
            return Client::through_relay(base, channel, gate);
        }
        let gate = if server.has_token && token.is_none() {
            AuthGate::held()
        } else {
            AuthGate::new()
        };
        Client::with_token_and_gate(&server.base_url, token.cloned(), Arc::new(gate))
    }

    pub fn is_relay(&self) -> bool {
        self.is_relay
    }

    pub fn relay_channel(&self) -> Option<&Arc<super::relay::RelayChannel>> {
        self.relay_channel.as_ref()
    }

    pub fn auth_gate(&self) -> &Arc<AuthGate> {
        &self.auth_gate
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn token(&self) -> Option<&Token> {
        self.token.as_ref()
    }

    /// The body and the `x-has-more` header of one `GET`.
    pub(crate) fn get(&self, path: &str) -> Result<(String, bool), String> {
        let url = format!("{}{path}", self.base);
        let mut response = self.agent.get(&url).call().map_err(format_ureq_error)?;
        let status = response.status().as_u16();
        let has_more = response
            .headers()
            .get("x-has-more")
            .is_some_and(|v| v.as_bytes() == b"true");
        let body = response
            .body_mut()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_to_string()
            .map_err(|e| e.to_string())?;
        if !(200..300).contains(&status) {
            return Err(error_message(status, &body));
        }
        Ok((body, has_more))
    }

    /// Sends a JSON `PUT` and returns `(status, body)`.
    pub(crate) fn put_json(&self, path: &str, payload: &str) -> Result<(u16, String), String> {
        let url = format!("{}{path}", self.base);
        let mut response = self
            .agent
            .put(&url)
            .config()
            .http_status_as_error(false)
            .build()
            .header("content-type", "application/json")
            .send(payload)
            .map_err(format_ureq_error)?;
        let status = response.status().as_u16();
        let body = response.body_mut().read_to_string().unwrap_or_default();
        Ok((status, body))
    }

    /// Tells the daemon the person has seen this chat.
    pub fn mark_read(&self, session_id: &str) -> Result<(), String> {
        let url = format!("{}/api/sessions/{session_id}/read", self.base);
        let response = self
            .agent
            .post(&url)
            .send_empty()
            .map_err(format_ureq_error)?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(format!("The daemon answered {status}"));
        }
        Ok(())
    }

    /// The shared UI state document (`GET /api/ui-state`).
    pub fn ui_state(&self) -> Result<UiState, String> {
        parse_ui_state(&self.get("/api/ui-state")?.0)
    }

    /// The order the person arranged the bots in, from the shared UI state.
    pub fn bot_order(&self) -> Result<Vec<String>, String> {
        Ok(self.ui_state()?.bot_order)
    }

    /// Sends a `PUT /api/ui-state` patch containing **only** `bot_order`.
    /// Returns `Ok(Ok(saved))` on 2xx, `Ok(Err(current))` on 409 `revision_conflict`, or `Err`.
    pub fn put_bot_order(
        &self,
        base_revision: u64,
        bot_order: &[String],
    ) -> Result<Result<UiState, Option<UiState>>, String> {
        let url = format!("{}/api/ui-state", self.base);
        let payload = serde_json::json!({
            "base_revision": base_revision,
            "patch": {
                "bot_order": bot_order,
            },
        })
        .to_string();
        let mut response = self
            .agent
            .put(&url)
            .config()
            .http_status_as_error(false)
            .build()
            .header("content-type", "application/json")
            .send(payload)
            .map_err(|e| e.to_string())?;
        let status = response.status().as_u16();
        let body = response.body_mut().read_to_string().unwrap_or_default();
        if (200..300).contains(&status) {
            return parse_ui_state(&body).map(Ok);
        }
        if status == 409 {
            let current = serde_json::from_str::<serde_json::Value>(&body)
                .ok()
                .and_then(|v| v.get("current").cloned())
                .and_then(|v| serde_json::from_value::<UiState>(v).ok());
            return Ok(Err(current));
        }
        Err(error_message(status, &body))
    }

    /// Replays `batch` onto the current order and saves it with revision checking, retrying on
    /// 409 `revision_conflict` up to [`ORDER_WRITE_ATTEMPTS`] times (matching `useUiStateSync.ts`).
    pub fn write_bot_order(
        &self,
        base_revision: u64,
        base_order: &[String],
        batch: &[PendingMove],
    ) -> Result<UiState, String> {
        let mut rev = base_revision;
        let mut order = base_order.to_vec();
        for attempt in 1..=ORDER_WRITE_ATTEMPTS {
            let next = replay_moves(&order, batch);
            match self.put_bot_order(rev, &next)? {
                Ok(saved) => return Ok(saved),
                Err(_) if attempt >= ORDER_WRITE_ATTEMPTS => {
                    return Err("revision_conflict".to_owned());
                }
                Err(_) => {
                    let fresh = self.ui_state()?;
                    rev = fresh.revision;
                    order = fresh.bot_order;
                }
            }
        }
        Err("revision_conflict".to_owned())
    }

    /// Fetches one session record via `GET /api/sessions/{session_id}`.
    pub fn session(
        &self,
        session_id: &str,
    ) -> Result<Option<super::overview::types::Session>, String> {
        let (body, _) = self.get(&format!("/api/sessions/{session_id}"))?;
        serde_json::from_str(&body)
            .map(Some)
            .map_err(|e| format!("bad session JSON: {e}"))
    }

    /// The branch a chat's folder is on; `None` outside a repository.
    /// The models' names, by id.
    pub fn models(&self) -> Result<Vec<Model>, String> {
        parse_models(&self.get("/api/models")?.0)
    }

    pub fn favorites(&self) -> Result<Vec<String>, String> {
        parse_favorites(&self.get("/api/models/favorites")?.0)
    }

    pub fn engines(&self) -> Result<Vec<Engine>, String> {
        parse_engines(&self.get("/api/models/engines")?.0)
    }

    pub fn set_favorites(&self, ids: &[String]) -> Result<(), String> {
        let url = format!("{}/api/models/favorites", self.base);
        let response = self
            .agent
            .put(&url)
            .header("content-type", "application/json")
            .send(serde_json::json!({ "models": ids }).to_string())
            .map_err(format_ureq_error)?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(format!("The daemon answered {status}"));
        }
        Ok(())
    }

    /// Pins or unpins a session via `PATCH /api/sessions/{session_id}`.
    pub fn pin_session(
        &self,
        session_id: &str,
        pinned: bool,
    ) -> Result<crate::model::overview::types::Session, String> {
        let url = format!("{}/api/sessions/{session_id}", self.base);
        let body = serde_json::json!({ "pinned": pinned });
        let response = self
            .agent
            .patch(&url)
            .header("content-type", "application/json")
            .send(body.to_string())
            .map_err(format_ureq_error)?;
        let status = response.status().as_u16();
        let text = response.into_body().read_to_string().unwrap_or_default();
        if !(200..300).contains(&status) {
            return Err(format!("The daemon answered {status}"));
        }
        serde_json::from_str(&text).map_err(|e| format!("unexpected session response: {e}"))
    }

    /// Makes `model` the chat's model, saying how to hand the history over if that was asked.
    pub fn set_model(
        &self,
        session_id: &str,
        model: &str,
        strategy: Option<&str>,
    ) -> Result<(), String> {
        let url = format!("{}/api/sessions/{session_id}", self.base);
        let mut body = serde_json::json!({ "selected_model": model });
        if let Some(strategy) = strategy {
            body["migration_strategy"] = strategy.into();
        }
        let response = self
            .agent
            .patch(&url)
            .header("content-type", "application/json")
            .send(body.to_string())
            .map_err(format_ureq_error)?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(format!("The daemon answered {status}"));
        }
        Ok(())
    }

    pub fn switch_preview(&self, session_id: &str, model: &str) -> Result<SwitchPreview, String> {
        let path = format!(
            "/api/sessions/{session_id}/migration-preview?model={}",
            query(model)
        );
        serde_json::from_str(&self.get(&path)?.0)
            .map_err(|e| format!("unexpected preview response: {e}"))
    }

    pub fn migration_record(
        &self,
        session_id: &str,
    ) -> Result<super::compaction::MigrationRecord, String> {
        serde_json::from_str(&self.get(&format!("/api/sessions/{session_id}"))?.0)
            .map_err(|e| format!("bad session JSON: {e}"))
    }

    pub fn bots(&self) -> Result<Vec<Bot>, String> {
        parse_bots(&self.get("/api/bots")?.0)
    }

    pub fn health(&self) -> Result<HealthInfo, String> {
        parse_health(&self.get("/api/health")?.0)
    }

    pub fn utility_models(&self) -> Result<UtilityModels, String> {
        parse_utility_models(&self.get("/api/utility-models")?.0)
    }

    pub fn put_utility_models(&self, patch: &UtilityModelsPatch) -> Result<UtilityModels, String> {
        let url = format!("{}/api/utility-models", self.base);
        let payload = serde_json::to_string(patch).map_err(|e| e.to_string())?;
        let mut response = self
            .agent
            .put(&url)
            .config()
            .http_status_as_error(false)
            .build()
            .header("content-type", "application/json")
            .send(payload)
            .map_err(|e| e.to_string())?;
        let status = response.status().as_u16();
        let body = response.body_mut().read_to_string().unwrap_or_default();
        if (200..300).contains(&status) {
            return parse_utility_models(&body);
        }
        Err(error_message(status, &body))
    }

    pub fn utility_concurrency(&self) -> Result<Option<u32>, String> {
        let url = format!("{}/api/utility/concurrency", self.base);
        let mut response = self
            .agent
            .get(&url)
            .config()
            .http_status_as_error(false)
            .build()
            .call()
            .map_err(|e| e.to_string())?;
        let status = response.status().as_u16();
        let body = response.body_mut().read_to_string().unwrap_or_default();
        if status == 404 {
            return Ok(None);
        }
        if (200..300).contains(&status) {
            return parse_utility_concurrency(&body).map(Some);
        }
        Err(error_message(status, &body))
    }

    pub fn set_utility_concurrency(&self, limit: u32) -> Result<u32, String> {
        let url = format!("{}/api/utility/concurrency", self.base);
        let payload = serde_json::json!({ "limit": limit }).to_string();
        let mut response = self
            .agent
            .put(&url)
            .config()
            .http_status_as_error(false)
            .build()
            .header("content-type", "application/json")
            .send(payload)
            .map_err(|e| e.to_string())?;
        let status = response.status().as_u16();
        let body = response.body_mut().read_to_string().unwrap_or_default();
        if (200..300).contains(&status) {
            return parse_utility_concurrency(&body);
        }
        Err(error_message(status, &body))
    }

    /// The permission switches of a personal bot; what they can enforce depends on the model.
    pub fn permissions(&self, model: &str) -> Result<Vec<PermissionInfo>, String> {
        let path = if model.is_empty() {
            "/api/bot-permissions".to_owned()
        } else {
            format!("/api/bot-permissions?model={}", query(model))
        };
        parse_permissions(&self.get(&path)?.0)
    }

    /// Forks a bot via `POST /api/bots/{id}/fork`.
    pub fn fork_bot(&self, bot_id: &str, body: &ForkBotRequest) -> Result<Bot, String> {
        let url = format!("{}/api/bots/{}/fork", self.base, query(bot_id));
        let payload = serde_json::to_string(body).map_err(|e| e.to_string())?;
        let mut response = self
            .agent
            .post(&url)
            .config()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .header("content-type", "application/json")
            .send(payload)
            .map_err(|e| e.to_string())?;
        let status = response.status().as_u16();
        let text = response.body_mut().read_to_string().unwrap_or_default();
        if (200..300).contains(&status) {
            return serde_json::from_str::<Bot>(&text)
                .map_err(|e| format!("unexpected fork response: {e}"));
        }
        Err(error_message(status, &text))
    }

    pub fn access(&self, bot_id: &str) -> Result<Vec<AccessRequest>, String> {
        parse_access(&self.get(&format!("/api/bots/{bot_id}/access"))?.0)
    }

    pub fn processes(&self, session_id: &str) -> Result<Vec<BackgroundProcessWire>, String> {
        parse_processes(
            &self
                .get(&format!("/api/sessions/{session_id}/processes"))?
                .0,
        )
    }

    pub fn messages(&self, session_id: &str, before: Option<&str>) -> Result<Page, String> {
        if self.is_relay {
            // The relay only forwards a small allow-list of response headers, so `x-has-more`
            // never arrives. Ask for one extra message and drop the oldest surplus if present.
            let mut path = format!(
                "/api/sessions/{session_id}/messages?limit={}",
                PAGE_SIZE + 1
            );
            if let Some(before) = before {
                path.push_str("&before=");
                path.push_str(before);
            }
            let (body, _) = self.get(&path)?;
            let mut messages = parse_messages(&body)?;
            let has_more = messages.len() > PAGE_SIZE;
            if has_more {
                messages.drain(..messages.len() - PAGE_SIZE);
            }
            return Ok(Page { messages, has_more });
        }
        let (body, has_more) = self.get(&messages_path(session_id, before))?;
        Ok(Page {
            messages: parse_messages(&body)?,
            has_more,
        })
    }

    /// Reads raw bytes from `path`, enforcing `max_bytes` while streaming regardless of headers.
    pub fn get_bytes_limited(&self, path: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
        let url = format!("{}{path}", self.base);
        let mut response = self
            .agent
            .get(&url)
            .config()
            .http_status_as_error(false)
            .build()
            .call()
            .map_err(|e| e.to_string())?;
        let status = response.status().as_u16();
        if status == 404 {
            return Err("Picture not found".to_owned());
        }
        if !(200..300).contains(&status) {
            return Err(format!("The daemon answered {status}"));
        }
        super::pictures::read_limited(response.body_mut().as_reader(), max_bytes)
    }

    /// Downloads a sent picture attachment from the daemon.
    pub fn attachment(
        &self,
        session_id: &str,
        name: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, String> {
        if !super::pictures::is_safe_name(name) {
            return Err("Invalid attachment name".to_owned());
        }
        self.get_bytes_limited(&attachment_path(session_id, name), max_bytes)
    }

    /// Downloads an absolute local image file through the daemon (never opened from disk).
    pub fn image(
        &self,
        session_id: &str,
        abs_path: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, String> {
        if !super::pictures::is_absolute_local_path(abs_path) {
            return Err("Only absolute local image paths are allowed".to_owned());
        }
        self.get_bytes_limited(&image_path(session_id, abs_path), max_bytes)
    }
}
