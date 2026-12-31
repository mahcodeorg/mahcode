//! Where the app reads from: the daemon, or a folder of saved responses (`--fixtures`), which
//! keeps development and screenshots off the live daemon.
//!
//! A fixtures folder holds `bots.json` (optionally `models.json`, `favorites.json`, `engines.json`, `ui-state.json` and
//! `git_<session id>.json`), and per chat `m_<session id>.json` (the whole page, or
//! several pages' worth, oldest first) with an optional `m_<session id>.more` holding `true`.

use std::path::{Path, PathBuf};

use super::api::{self, Client, ForkBotRequest, PAGE_SIZE, UtilityModelsPatch};
use super::app_prefs::HealthInfo;
use super::git::{self, GitStatus};
use super::overview::types::UtilityModels;
use super::sidebar::order::PendingMove;
use super::sidebar::types::UiState;
use super::types::{AccessRequest, Bot, Engine, Model, Page, PermissionInfo, SwitchPreview};
use super::wire::BackgroundProcessWire;

#[derive(Clone)]
pub enum Source {
    Daemon(Client),
    Fixtures(PathBuf),
}

impl Source {
    /// What an error message calls this source.
    pub fn name(&self) -> String {
        match self {
            Source::Daemon(client) => client.base().to_owned(),
            // A fixture folder may name itself (`name.txt`), so a picture shows an invented
            // server name and not the path it was made from.
            Source::Fixtures(dir) => std::fs::read_to_string(dir.join("name.txt"))
                .ok()
                .map(|name| name.trim().to_owned())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| dir.display().to_string()),
        }
    }

    pub fn bots(&self) -> Result<Vec<Bot>, String> {
        match self {
            Source::Daemon(client) => client.bots(),
            Source::Fixtures(dir) => {
                let path = dir.join("bots.json");
                let body = std::fs::read_to_string(&path)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                api::parse_bots(&body)
            }
        }
    }

    pub fn session(
        &self,
        session_id: &str,
    ) -> Result<Option<super::overview::types::Session>, String> {
        match self {
            Source::Fixtures(dir) => {
                let raw = match std::fs::read_to_string(dir.join("sessions.json")) {
                    Ok(s) => s,
                    Err(_) => return Ok(None),
                };
                let list: Vec<super::overview::types::Session> =
                    serde_json::from_str(&raw).unwrap_or_default();
                Ok(list.into_iter().find(|s| s.id == session_id))
            }
            Source::Daemon(client) => client.session(session_id),
        }
    }

    pub fn health(&self) -> Result<Option<HealthInfo>, String> {
        match self {
            Source::Daemon(client) => client.health().map(Some),
            Source::Fixtures(dir) => match std::fs::read_to_string(dir.join("health.json")) {
                Ok(body) => api::parse_health(&body).map(Some),
                Err(_) => Ok(None),
            },
        }
    }

    pub fn utility_models(&self) -> Result<UtilityModels, String> {
        match self {
            Source::Daemon(client) => client.utility_models(),
            Source::Fixtures(dir) => {
                if let Ok(message) = std::fs::read_to_string(dir.join("utility.error")) {
                    return Err(message.trim().to_owned());
                }
                saved(dir, "utility.json", api::parse_utility_models)
            }
        }
    }

    pub fn put_utility_models(&self, patch: &UtilityModelsPatch) -> Result<UtilityModels, String> {
        match self {
            Source::Daemon(client) => client.put_utility_models(patch),
            Source::Fixtures(_) => Err("Saved responses are read only".to_owned()),
        }
    }

    pub fn utility_concurrency(&self) -> Result<Option<u32>, String> {
        match self {
            Source::Daemon(client) => client.utility_concurrency(),
            Source::Fixtures(dir) => {
                match std::fs::read_to_string(dir.join("utility_concurrency.json")) {
                    Ok(body) => api::parse_utility_concurrency(&body).map(Some),
                    Err(_) => Ok(None),
                }
            }
        }
    }

    pub fn set_utility_concurrency(&self, limit: u32) -> Result<u32, String> {
        match self {
            Source::Daemon(client) => client.set_utility_concurrency(limit),
            Source::Fixtures(_) => Err("Saved responses are read only".to_owned()),
        }
    }

    /// Only the daemon keeps what was read.
    pub fn mark_read(&self, session_id: &str) -> Result<(), String> {
        match self {
            Source::Daemon(client) => client.mark_read(session_id),
            Source::Fixtures(_) => Ok(()),
        }
    }

    pub fn ui_state(&self) -> Result<UiState, String> {
        match self {
            Source::Daemon(client) => client.ui_state(),
            Source::Fixtures(dir) => saved(dir, "ui-state.json", api::parse_ui_state),
        }
    }

    pub fn workspace_layout(
        &self,
        workspace_id: &str,
    ) -> Result<super::layout::LayoutDocument, String> {
        match self {
            Source::Daemon(client) => {
                super::layout::sync::get_workspace_layout(client, workspace_id)
            }
            Source::Fixtures(dir) => {
                let specific = dir.join(format!("layout_{workspace_id}.json"));
                let path = if specific.exists() {
                    specific
                } else {
                    dir.join("layout.json")
                };
                match std::fs::read_to_string(&path) {
                    Ok(body) => serde_json::from_str(&body)
                        .map_err(|e| format!("unexpected workspace layout response: {e}")),
                    Err(_) => Ok(super::layout::LayoutDocument {
                        workspace_id: workspace_id.to_owned(),
                        revision: 0,
                        layout: None,
                    }),
                }
            }
        }
    }

    pub fn put_workspace_layout(
        &self,
        workspace_id: &str,
        req: &super::layout::PutLayoutRequest,
    ) -> Result<Result<super::layout::LayoutDocument, super::layout::LayoutDocument>, String> {
        match self {
            Source::Daemon(client) => {
                super::layout::sync::put_workspace_layout(client, workspace_id, req)
            }
            Source::Fixtures(_) => Ok(Ok(super::layout::LayoutDocument {
                workspace_id: workspace_id.to_owned(),
                revision: req.base_revision + 1,
                layout: Some(req.layout.clone()),
            })),
        }
    }

    pub fn bot_order(&self) -> Result<Vec<String>, String> {
        match self {
            Source::Daemon(client) => client.bot_order(),
            Source::Fixtures(dir) => saved(dir, "ui-state.json", api::parse_bot_order),
        }
    }

    /// Fixtures are read only and never written to.
    pub fn write_bot_order(
        &self,
        base_revision: u64,
        base_order: &[String],
        batch: &[PendingMove],
    ) -> Result<UiState, String> {
        match self {
            Source::Daemon(client) => client.write_bot_order(base_revision, base_order, batch),
            Source::Fixtures(_) => Err("Saved responses are read only".to_owned()),
        }
    }

    pub fn models(&self) -> Result<Vec<Model>, String> {
        match self {
            Source::Daemon(client) => client.models(),
            Source::Fixtures(dir) => saved(dir, "models.json", api::parse_models),
        }
    }

    pub fn favorites(&self) -> Result<Vec<String>, String> {
        match self {
            Source::Daemon(client) => client.favorites(),
            Source::Fixtures(dir) => saved(dir, "favorites.json", api::parse_favorites),
        }
    }

    pub fn engines(&self) -> Result<Vec<Engine>, String> {
        match self {
            Source::Daemon(client) => client.engines(),
            Source::Fixtures(dir) => saved(dir, "engines.json", api::parse_engines),
        }
    }

    /// Fixtures are never written to.
    pub fn set_favorites(&self, ids: &[String]) -> Result<(), String> {
        match self {
            Source::Daemon(client) => client.set_favorites(ids),
            Source::Fixtures(_) => Ok(()),
        }
    }

    pub fn pin_session(
        &self,
        session_id: &str,
        pinned: bool,
    ) -> Result<crate::model::overview::types::Session, String> {
        match self {
            Source::Daemon(client) => client.pin_session(session_id, pinned),
            Source::Fixtures(_) => Err("Saved responses are read only".to_owned()),
        }
    }

    pub fn set_model(
        &self,
        session_id: &str,
        model: &str,
        strategy: Option<&str>,
    ) -> Result<(), String> {
        match self {
            Source::Daemon(client) => client.set_model(session_id, model, strategy),
            Source::Fixtures(_) => Ok(()),
        }
    }

    pub fn switch_preview(&self, session_id: &str, model: &str) -> Result<SwitchPreview, String> {
        match self {
            Source::Daemon(client) => client.switch_preview(session_id, model),
            Source::Fixtures(_) => Ok(SwitchPreview::default()),
        }
    }

    pub fn migration_record(
        &self,
        session_id: &str,
    ) -> Result<super::compaction::MigrationRecord, String> {
        match self {
            Source::Daemon(client) => client.migration_record(session_id),
            Source::Fixtures(_) => Ok(Default::default()),
        }
    }

    pub fn handoff_preference(
        &self,
        session_id: &str,
    ) -> Result<super::handoff::HandoffPreference, String> {
        match self {
            Source::Daemon(client) => client.handoff_preference(session_id),
            Source::Fixtures(dir) => {
                saved(dir, &format!("handoff_model_{session_id}.json"), |body| {
                    serde_json::from_str(body).map_err(|e| e.to_string())
                })
            }
        }
    }

    pub fn handoff_record(
        &self,
        session_id: &str,
    ) -> Result<super::handoff::HandoffRecord, String> {
        match self {
            Source::Daemon(client) => client.handoff_record(session_id),
            Source::Fixtures(dir) => saved(dir, &format!("handoff_{session_id}.json"), |body| {
                serde_json::from_str(body).map_err(|e| e.to_string())
            }),
        }
    }

    pub fn git(&self, session_id: &str) -> Result<GitStatus, String> {
        match self {
            Source::Daemon(client) => client.git_status(session_id),
            Source::Fixtures(dir) => {
                saved(dir, &format!("git_{session_id}.json"), git::parse_status)
            }
        }
    }

    pub fn permissions(&self, model: &str) -> Result<Vec<PermissionInfo>, String> {
        match self {
            Source::Daemon(client) => client.permissions(model),
            Source::Fixtures(dir) => saved(dir, "bot-permissions.json", api::parse_permissions),
        }
    }

    /// Fixtures are read only and never forked.
    pub fn fork_bot(&self, bot_id: &str, body: &ForkBotRequest) -> Result<Bot, String> {
        match self {
            Source::Daemon(client) => client.fork_bot(bot_id, body),
            Source::Fixtures(_) => Err("Saved responses are read only".to_owned()),
        }
    }

    pub fn access(&self, bot_id: &str) -> Result<Vec<AccessRequest>, String> {
        match self {
            Source::Daemon(client) => client.access(bot_id),
            Source::Fixtures(dir) => {
                match std::fs::read_to_string(dir.join(format!("access_{bot_id}.json"))) {
                    Ok(body) => api::parse_access(&body),
                    Err(_) => Ok(Vec::new()),
                }
            }
        }
    }

    pub fn processes(&self, session_id: &str) -> Result<Vec<BackgroundProcessWire>, String> {
        match self {
            Source::Daemon(client) => client.processes(session_id),
            Source::Fixtures(dir) => {
                match std::fs::read_to_string(dir.join(format!("processes_{session_id}.json"))) {
                    Ok(body) => api::parse_processes(&body),
                    Err(_) => Ok(Vec::new()),
                }
            }
        }
    }

    pub fn process_log(
        &self,
        process_id: &str,
        tail_bytes: usize,
    ) -> Result<super::api_processes::ProcessLogResponse, String> {
        match self {
            Source::Daemon(client) => client.process_log(process_id, tail_bytes),
            Source::Fixtures(dir) => {
                let path = dir.join(format!("process_log_{process_id}.json"));
                match std::fs::read_to_string(path) {
                    Ok(body) => super::api_processes::parse_process_log(&body),
                    Err(_) => Ok(super::api_processes::ProcessLogResponse::default()),
                }
            }
        }
    }

    /// Fixtures are read only and never kill processes.
    pub fn kill_process(&self, process_id: &str) -> Result<BackgroundProcessWire, String> {
        match self {
            Source::Daemon(client) => client.kill_process(process_id),
            Source::Fixtures(_) => Err("Saved responses are read only".to_owned()),
        }
    }

    pub fn messages(&self, session_id: &str, before: Option<&str>) -> Result<Page, String> {
        match self {
            Source::Daemon(client) => client.messages(session_id, before),
            Source::Fixtures(dir) => {
                let path = dir.join(format!("m_{session_id}.json"));
                let Ok(body) = std::fs::read_to_string(&path) else {
                    return Ok(Page::default());
                };
                let mut messages = api::parse_messages(&body)?;
                let end = match before {
                    Some(id) => messages.iter().position(|m| m.id == id).unwrap_or(0),
                    None => messages.len(),
                };
                let start = end.saturating_sub(PAGE_SIZE);
                let more = std::fs::read_to_string(dir.join(format!("m_{session_id}.more")))
                    .is_ok_and(|s| s.trim() == "true");
                // A saved "more" says older messages exist on the daemon, not in this file.
                let has_more = start > 0 || (before.is_none() && more);
                messages.truncate(end);
                messages.drain(..start);
                Ok(Page { messages, has_more })
            }
        }
    }

    pub fn attachment(
        &self,
        session_id: &str,
        name: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, String> {
        match self {
            Source::Daemon(client) => client.attachment(session_id, name, max_bytes),
            Source::Fixtures(dir) => {
                if !super::pictures::is_safe_name(name)
                    || !super::pictures::is_safe_name(session_id)
                {
                    return Err("Invalid attachment name".to_owned());
                }
                let scoped = dir.join("attachments").join(session_id).join(name);
                let fallback = dir.join("attachments").join(name);
                let target = if scoped.is_file() { scoped } else { fallback };
                let file =
                    std::fs::File::open(&target).map_err(|_| "Picture not found".to_owned())?;
                super::pictures::read_limited(file, max_bytes)
            }
        }
    }

    pub fn image(
        &self,
        session_id: &str,
        abs_path: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, String> {
        match self {
            Source::Daemon(client) => client.image(session_id, abs_path, max_bytes),
            Source::Fixtures(dir) => {
                if !super::pictures::is_absolute_local_path(abs_path) {
                    return Err("Only absolute local image paths are allowed".to_owned());
                }
                let Some(base) = super::pictures::safe_image_basename(abs_path) else {
                    return Err("Picture not found".to_owned());
                };
                // Fixtures only ever read from inside the fixtures folder, never arbitrary paths.
                let target = dir.join("images").join(base);
                let file =
                    std::fs::File::open(&target).map_err(|_| "Picture not found".to_owned())?;
                super::pictures::read_limited(file, max_bytes)
            }
        }
    }
}

/// An optional fixtures file: nothing saved reads as nothing.
fn saved<T: Default>(
    dir: &Path,
    name: &str,
    parse: impl Fn(&str) -> Result<T, String>,
) -> Result<T, String> {
    match std::fs::read_to_string(dir.join(name)) {
        Ok(body) => parse(&body),
        Err(_) => Ok(T::default()),
    }
}
