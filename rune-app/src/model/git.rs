//! A session's git folder (`routes_git.rs`): its branches, switching, and a new worktree.

use std::time::Duration;

use serde::Deserialize;

use super::api::{Client, error_message, query};
use super::overview::types::Session;

/// `GET /api/sessions/{id}/git`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct GitStatus {
    pub is_git_repo: bool,
    pub current_branch: Option<String>,
    pub branches: Vec<String>,
    pub is_dirty: bool,
    pub is_worktree: bool,
    pub working_dir: String,
    pub has_messages: bool,
}

impl GitStatus {
    pub fn label(&self) -> &str {
        self.current_branch.as_deref().unwrap_or("detached")
    }
}

pub fn parse_status(body: &str) -> Result<GitStatus, String> {
    serde_json::from_str(body).map_err(|e| format!("unexpected git response: {e}"))
}

/// `POST /api/sessions/{id}/git/worktree`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Worktree {
    pub session: Session,
    pub git: GitStatus,
    pub created_new_session: bool,
}

/// The web's words for a refused action (`formatBranchError`).
pub fn refusal(status: u16, body: &str) -> String {
    let code = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("error").and_then(|c| c.as_str()).map(str::to_owned));
    match code.as_deref() {
        Some("git_not_installed") => "Git is not installed on this machine.".to_owned(),
        Some("not_a_git_repo" | "not_git") => "This folder is not a Git repository.".to_owned(),
        _ => error_message(status, body),
    }
}

impl Client {
    pub fn git_status(&self, session_id: &str) -> Result<GitStatus, String> {
        parse_status(
            &self
                .get(&format!("/api/sessions/{}/git", query(session_id)))?
                .0,
        )
    }

    fn git_post(
        &self,
        session_id: &str,
        action: &str,
        body: serde_json::Value,
    ) -> Result<String, String> {
        let url = format!(
            "{}/api/sessions/{}/git/{action}",
            self.base(),
            query(session_id)
        );
        let mut response = self
            .agent
            .post(&url)
            .config()
            .http_status_as_error(false)
            // A worktree of a large project takes a while.
            .timeout_global(Some(Duration::from_secs(120)))
            .build()
            .header("content-type", "application/json")
            .send(body.to_string())
            .map_err(super::api::format_ureq_error)?;
        let status = response.status().as_u16();
        let text = response.body_mut().read_to_string().unwrap_or_default();
        if (200..300).contains(&status) {
            Ok(text)
        } else {
            Err(refusal(status, &text))
        }
    }

    pub fn git_checkout(&self, session_id: &str, branch: &str) -> Result<GitStatus, String> {
        parse_status(&self.git_post(
            session_id,
            "checkout",
            serde_json::json!({ "branch": branch }),
        )?)
    }

    pub fn git_worktree(
        &self,
        session_id: &str,
        base_branch: Option<&str>,
    ) -> Result<Worktree, String> {
        let mut body = serde_json::json!({});
        if let Some(base) = base_branch {
            body["base_branch"] = base.into();
        }
        serde_json::from_str(&self.git_post(session_id, "worktree", body)?)
            .map_err(|e| format!("unexpected worktree response: {e}"))
    }
}
