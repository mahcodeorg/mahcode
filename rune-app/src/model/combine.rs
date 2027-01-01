//! The existing daemon combine routes and their live job payload.

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::compaction::ModelRetry;
use super::overview::types::Session;
use super::settings::api::{call_json, daemon, encode, fixture_read};
use super::source::Source;

const PATH: &str = "/api/sessions/combine";

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Job {
    pub job_id: String,
    pub status: String,
    pub completed: usize,
    pub total: usize,
    pub session_ids: Vec<String>,
    pub target_session_id: Option<String>,
    pub error: Option<String>,
    pub retry: Option<ModelRetry>,
    pub queued: bool,
}

impl Job {
    pub fn needs_attention(&self) -> bool {
        matches!(self.status.as_str(), "paused" | "failed")
    }

    pub fn label(&self, sidebar: bool) -> String {
        match self.status.as_str() {
            "summarizing" if self.total > 0 => {
                let verb = if sidebar { "Combining" } else { "Summarizing" };
                return format!("{verb} {}/{}…", self.completed, self.total);
            }
            "summarizing" => "Summarizing…",
            "synthesizing" => "Cross-referencing summaries…",
            "saving_memory" => "Saving to memory…",
            "committing" => "Creating combined session…",
            "cleaning_up" => "Cleaning up…",
            "paused" => "Combine paused",
            "failed" => "Combine failed",
            "done" => "Combined",
            _ => "Combining…",
        }
        .to_owned()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Start {
    pub session_ids: Vec<String>,
    pub delete_sources: bool,
    pub save_memory: bool,
    pub title: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Query {
    List,
    Start(Start),
    Resume(String),
    Cancel(String),
    Target(String),
}

#[derive(Debug)]
pub enum Answer {
    Jobs(Vec<Job>),
    Job(Job),
    Cancelled(String),
    Target(Box<Session>),
}

pub fn fetch(source: &Source, query: &Query) -> Result<Answer, String> {
    if let (Source::Fixtures(dir), Query::List) = (source, query) {
        return fixture_read(dir, "combine_jobs", "[]")
            .map(Answer::Jobs)
            .map_err(|error| error.message);
    }
    let client = daemon(source).map_err(|error| error.message)?;
    let result = match query {
        Query::List => call_json(client, "GET", PATH, None, 15, "combine jobs").map(Answer::Jobs),
        Query::Start(start) => {
            call_json(client, "POST", PATH, Some(&json!(start)), 15, "combine job").map(Answer::Job)
        }
        Query::Resume(id) => call_json(
            client,
            "POST",
            &format!("{PATH}/{}/resume", encode(id)),
            Some(&json!({})),
            15,
            "combine job",
        )
        .map(Answer::Job),
        Query::Cancel(id) => call_json::<serde_json::Value>(
            client,
            "POST",
            &format!("{PATH}/{}/cancel", encode(id)),
            Some(&json!({})),
            15,
            "cancelled combine job",
        )
        .map(|_| Answer::Cancelled(id.clone())),
        Query::Target(id) => call_json(
            client,
            "GET",
            &format!("/api/sessions/{}", encode(id)),
            None,
            15,
            "combined session",
        )
        .map(Answer::Target),
    };
    result.map_err(|error| error.message)
}
