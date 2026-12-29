//! HTTP access to the daemon's chats: reads, and marking a chat as read. The few actions of
//! the bot overview are in [`super::overview::api`].

use std::time::Duration;

use super::types::{AccessRequest, Bot, Message, Model, Page};

/// How many messages one page asks for.
pub const PAGE_SIZE: usize = 60;

pub fn parse_bots(body: &str) -> Result<Vec<Bot>, String> {
    serde_json::from_str(body).map_err(|e| format!("unexpected bots response: {e}"))
}

pub fn parse_messages(body: &str) -> Result<Vec<Message>, String> {
    serde_json::from_str(body).map_err(|e| format!("unexpected messages response: {e}"))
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
    #[derive(serde::Deserialize)]
    struct UiState {
        #[serde(default)]
        bot_order: Vec<String>,
    }
    serde_json::from_str::<UiState>(body)
        .map(|s| s.bot_order)
        .map_err(|e| format!("unexpected UI state response: {e}"))
}

pub fn parse_branch(body: &str) -> Result<Option<String>, String> {
    #[derive(serde::Deserialize)]
    struct Git {
        #[serde(default)]
        current_branch: Option<String>,
    }
    serde_json::from_str::<Git>(body)
        .map(|g| g.current_branch)
        .map_err(|e| format!("unexpected git response: {e}"))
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
}

impl Client {
    pub fn new(base: &str) -> Client {
        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(4)))
            .timeout_global(Some(Duration::from_secs(30)))
            .build()
            .into();
        Client {
            base: base.trim_end_matches('/').to_owned(),
            agent,
        }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    /// The body and the `x-has-more` header of one `GET`.
    pub(crate) fn get(&self, path: &str) -> Result<(String, bool), String> {
        let url = format!("{}{path}", self.base);
        let mut response = self.agent.get(&url).call().map_err(|e| e.to_string())?;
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
        Ok((body, has_more))
    }

    /// Tells the daemon the person has seen this chat.
    pub fn mark_read(&self, session_id: &str) -> Result<(), String> {
        let url = format!("{}/api/sessions/{session_id}/read", self.base);
        self.agent
            .post(&url)
            .send_empty()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// The order the person arranged the bots in, from the shared UI state.
    pub fn bot_order(&self) -> Result<Vec<String>, String> {
        parse_bot_order(&self.get("/api/ui-state")?.0)
    }

    /// The branch a chat's folder is on; `None` outside a repository.
    pub fn branch(&self, session_id: &str) -> Result<Option<String>, String> {
        parse_branch(&self.get(&format!("/api/sessions/{session_id}/git"))?.0)
    }

    /// The models' names, by id.
    pub fn models(&self) -> Result<Vec<Model>, String> {
        parse_models(&self.get("/api/models")?.0)
    }

    pub fn bots(&self) -> Result<Vec<Bot>, String> {
        parse_bots(&self.get("/api/bots")?.0)
    }

    pub fn access(&self, bot_id: &str) -> Result<Vec<AccessRequest>, String> {
        parse_access(&self.get(&format!("/api/bots/{bot_id}/access"))?.0)
    }

    pub fn messages(&self, session_id: &str, before: Option<&str>) -> Result<Page, String> {
        let (body, has_more) = self.get(&messages_path(session_id, before))?;
        Ok(Page {
            messages: parse_messages(&body)?,
            has_more,
        })
    }
}
