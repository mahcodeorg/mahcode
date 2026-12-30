//! The guide's requests. A fixtures folder answers the reads from saved files
//! (`onboarding.json`, `onboarding-setup.json`, `folders.json`, `engine-connect.json`,
//! `check-model.json`) and refuses every write.

use serde::Serialize;
use serde_json::{Value, json};

use super::types::{
    CheckResult, CliEngine, Code, ConnectView, FolderListing, Mark, NewProject, Progress, Setup,
};
use crate::model::api::query;
use crate::model::settings::api::{call_json, daemon, fixture_read};
use crate::model::settings::types::Refusal;
use crate::model::source::Source;
use crate::model::types::Bot;

/// An older daemon has no such route and answers 404.
pub fn progress(source: &Source) -> Result<Progress, Refusal> {
    match source {
        Source::Daemon(client) => call_json(client, "GET", "/api/onboarding", None, 30, "progress"),
        Source::Fixtures(dir) if dir.join("onboarding.json").exists() => {
            fixture_read(dir, "onboarding", "{}")
        }
        Source::Fixtures(_) => Err(Refusal::unreached("No saved progress".to_owned())),
    }
}

pub fn mark(source: &Source, mark: Mark) -> Result<(), Refusal> {
    let Source::Daemon(client) = source else {
        return Ok(());
    };
    let body = json!({ "state": mark.as_str() });
    call_json::<Value>(
        client,
        "PUT",
        "/api/onboarding",
        Some(&body),
        30,
        "progress",
    )
    .map(drop)
}

pub fn setup(source: &Source) -> Result<Setup, Refusal> {
    match source {
        Source::Daemon(client) => {
            call_json(client, "GET", "/api/onboarding/setup", None, 30, "setup")
        }
        Source::Fixtures(dir) => fixture_read(dir, "onboarding-setup", "{}"),
    }
}

pub fn check_model(source: &Source, model: &str) -> Result<CheckResult, Refusal> {
    match source {
        Source::Daemon(client) => call_json(
            client,
            "POST",
            "/api/onboarding/check-model",
            Some(&json!({ "model": model })),
            60,
            "model check",
        ),
        Source::Fixtures(dir) => fixture_read(dir, "check-model", r#"{"ok":true}"#),
    }
}

/// `None` opens the home folder; an empty path is asked for as such (Windows drives).
pub fn folders(source: &Source, path: Option<&str>) -> Result<FolderListing, Refusal> {
    match source {
        Source::Daemon(client) => {
            let url = match path {
                Some(path) => format!("/api/onboarding/folders?path={}", query(path)),
                None => "/api/onboarding/folders".to_owned(),
            };
            call_json(client, "GET", &url, None, 30, "folders")
        }
        Source::Fixtures(dir) => fixture_read(dir, "folders", "{}"),
    }
}

/// Registers the first project and returns its id.
pub fn create_project(source: &Source, body: &NewProject) -> Result<String, Refusal> {
    let client = daemon(source)?;
    let body = serde_json::to_value(body).map_err(|e| Refusal::unreached(e.to_string()))?;
    let answer: Value = call_json(
        client,
        "POST",
        "/api/onboarding/project",
        Some(&body),
        30,
        "project",
    )?;
    answer["project"]["id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| Refusal::unreached("unexpected project response".to_owned()))
}

/// A project bot in `project`, or a personal bot without one.
pub fn create_bot(
    source: &Source,
    project: Option<&str>,
    body: &impl Serialize,
) -> Result<Bot, Refusal> {
    let client = daemon(source)?;
    let url = match project {
        Some(id) => format!("/api/projects/{}/bots", query(id)),
        None => "/api/personal-bots".to_owned(),
    };
    let body = serde_json::to_value(body).map_err(|e| Refusal::unreached(e.to_string()))?;
    call_json(client, "POST", &url, Some(&body), 60, "bot")
}

/// Re-reads the model lists of the providers and engines.
pub fn refresh_models(source: &Source) -> Result<(), Refusal> {
    let Source::Daemon(client) = source else {
        return Ok(());
    };
    call_json::<Value>(client, "POST", "/api/models/refresh", None, 60, "refresh").map(drop)
}

fn connect_path(engine: CliEngine) -> String {
    format!("/api/models/engines/{}/connect", engine.as_str())
}

/// Installs the engine if it is missing and starts its sign-in.
pub fn connect(source: &Source, engine: CliEngine) -> Result<ConnectView, Refusal> {
    match source {
        Source::Daemon(client) => {
            call_json(client, "POST", &connect_path(engine), None, 30, "connect")
        }
        Source::Fixtures(_) => connect_status(source, engine),
    }
}

pub fn connect_status(source: &Source, engine: CliEngine) -> Result<ConnectView, Refusal> {
    match source {
        Source::Daemon(client) => {
            call_json(client, "GET", &connect_path(engine), None, 15, "connect")
        }
        Source::Fixtures(dir) if dir.join("engine-connect.json").exists() => {
            fixture_read(dir, "engine-connect", "{}")
        }
        Source::Fixtures(_) => Err(Refusal::unreached(
            "Saved responses are read only.".to_owned(),
        )),
    }
}

pub fn connect_code(
    source: &Source,
    engine: CliEngine,
    code: &Code,
) -> Result<ConnectView, Refusal> {
    let client = daemon(source)?;
    call_json(
        client,
        "POST",
        &format!("{}/code", connect_path(engine)),
        Some(&json!({ "code": code.0 })),
        15,
        "connect",
    )
}
