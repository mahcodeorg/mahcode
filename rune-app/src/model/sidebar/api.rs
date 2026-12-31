//! What the projects sidebar reads over HTTP or from saved responses.
//!
//! Every read is a `GET` the web sidebar makes too. The native app never writes UI state.
//!
//! A fixtures folder may hold `projects.json`, `workspaces_<project_id>.json`, `sessions.json`
//! and `ui-state.json`. A missing file reads as empty; a `<name>.error` beside it holds the
//! message of a failed read.

use std::path::Path;

use serde::de::DeserializeOwned;

use super::types::{Project, UiState, Workspace};
use crate::model::overview::types::Session;
use crate::model::source::Source;

/// One thing the sidebar reads.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Want {
    Projects,
    Workspaces(String),
    Sessions,
    UiState,
}

impl Want {
    pub fn path(&self) -> String {
        match self {
            Want::Projects => "/api/projects".to_owned(),
            Want::Workspaces(project_id) => {
                format!("/api/projects/{}/workspaces", encode(project_id))
            }
            Want::Sessions => "/api/sessions".to_owned(),
            Want::UiState => "/api/ui-state".to_owned(),
        }
    }

    fn file(&self) -> String {
        match self {
            Want::Projects => "projects".to_owned(),
            Want::Workspaces(project_id) => format!("workspaces_{project_id}"),
            Want::Sessions => "sessions".to_owned(),
            Want::UiState => "ui-state".to_owned(),
        }
    }
}

/// Percent-encodes a path segment.
fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// An answer to a [`Want`].
#[derive(Clone, Debug, PartialEq)]
pub enum Data {
    Projects(Vec<Project>),
    Workspaces(Vec<Workspace>),
    Sessions(Vec<Session>),
    UiState(Box<UiState>),
}

fn json<T: DeserializeOwned>(body: &str) -> Result<T, String> {
    serde_json::from_str(body).map_err(|e| format!("unexpected response: {e}"))
}

pub fn parse(want: &Want, body: &str) -> Result<Data, String> {
    Ok(match want {
        Want::Projects => Data::Projects(json(body)?),
        Want::Workspaces(_) => Data::Workspaces(json(body)?),
        Want::Sessions => Data::Sessions(super::super::overview::types::listed(json(body)?)),
        Want::UiState => Data::UiState(Box::new(json(body)?)),
    })
}

fn empty(want: &Want) -> Result<Data, String> {
    let body = match want {
        Want::UiState => "{}",
        Want::Projects | Want::Workspaces(_) | Want::Sessions => "[]",
    };
    parse(want, body)
}

pub fn fetch(source: &Source, want: &Want) -> Result<Data, String> {
    fetch_with(source, want, "")
}

/// `workspaces_query` is what the workspaces read adds to its path.
pub fn fetch_with(source: &Source, want: &Want, workspaces_query: &str) -> Result<Data, String> {
    match source {
        Source::Daemon(client) => {
            let mut path = want.path();
            if matches!(want, Want::Workspaces(_)) {
                path.push_str(workspaces_query);
            }
            parse(want, &client.get(&path)?.0)
        }
        Source::Fixtures(dir) => saved(dir, want),
    }
}

fn saved(dir: &Path, want: &Want) -> Result<Data, String> {
    let name = want.file();
    if let Ok(message) = std::fs::read_to_string(dir.join(format!("{name}.error"))) {
        return Err(message.trim().to_owned());
    }
    match std::fs::read_to_string(dir.join(format!("{name}.json"))) {
        Ok(body) => parse(want, &body),
        Err(_) => empty(want),
    }
}
