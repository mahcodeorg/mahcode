//! Holds the sidebar's last good data, errors and loading flags.
//! [`Store::apply`] is the one way fresh data gets in, so live events can call it later.

use std::collections::HashMap;

use super::api::{Data, Want};
use super::types::{Project, UiState, Workspace};
use crate::model::overview::types::Session;

#[derive(Clone, Debug, Default)]
pub struct Store {
    pub projects: Vec<Project>,
    pub projects_loaded: bool,
    pub projects_error: Option<String>,
    pub workspaces: HashMap<String, Vec<Workspace>>,
    pub workspace_errors: HashMap<String, String>,
    pub sessions: Vec<Session>,
    pub sessions_loaded: bool,
    pub sessions_error: Option<String>,
    pub ui_state: UiState,
    pub ui_state_loaded: bool,
    pub ui_state_error: Option<String>,
    /// Bumped whenever stored data actually changes, so views can key caches off it.
    pub revision: u64,
}

impl Store {
    /// Applies one fetched or live-pushed result. Returns `true` when anything visible changed.
    pub fn apply(&mut self, want: &Want, result: Result<Data, String>) -> bool {
        let changed = match (want, result) {
            (Want::Projects, Ok(Data::Projects(next))) => {
                let diff =
                    !self.projects_loaded || self.projects != next || self.projects_error.is_some();
                self.projects = next;
                self.projects_loaded = true;
                self.projects_error = None;
                diff
            }
            (Want::Projects, Err(err)) => {
                let diff = self.projects_error.as_deref() != Some(err.as_str());
                self.projects_error = Some(err);
                diff
            }
            (Want::Workspaces(project_id), Ok(Data::Workspaces(next))) => {
                let had_err = self.workspace_errors.remove(project_id).is_some();
                let same = self.workspaces.get(project_id) == Some(&next);
                if !same {
                    self.workspaces.insert(project_id.clone(), next);
                }
                !same || had_err
            }
            (Want::Workspaces(project_id), Err(err)) => {
                let diff =
                    self.workspace_errors.get(project_id).map(String::as_str) != Some(err.as_str());
                self.workspace_errors.insert(project_id.clone(), err);
                diff
            }
            (Want::Sessions, Ok(Data::Sessions(next))) => {
                let diff =
                    !self.sessions_loaded || self.sessions != next || self.sessions_error.is_some();
                self.sessions = next;
                self.sessions_loaded = true;
                self.sessions_error = None;
                diff
            }
            (Want::Sessions, Err(err)) => {
                let diff = self.sessions_error.as_deref() != Some(err.as_str());
                self.sessions_error = Some(err);
                diff
            }
            (Want::UiState, Ok(Data::UiState(next))) => {
                let next = *next;
                let diff =
                    !self.ui_state_loaded || self.ui_state != next || self.ui_state_error.is_some();
                self.ui_state = next;
                self.ui_state_loaded = true;
                self.ui_state_error = None;
                diff
            }
            (Want::UiState, Err(err)) => {
                let diff = self.ui_state_error.as_deref() != Some(err.as_str());
                self.ui_state_error = Some(err);
                diff
            }
            _ => false,
        };
        if changed {
            self.revision = self.revision.wrapping_add(1);
        }
        changed
    }

    pub fn session(&self, id: &str) -> Option<&Session> {
        self.sessions.iter().find(|s| s.id == id)
    }

    pub fn workspaces_for(&self, project_id: &str) -> &[Workspace] {
        self.workspaces
            .get(project_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn error(&self) -> Option<&str> {
        self.projects_error
            .as_deref()
            .or(self.sessions_error.as_deref())
            .or(self.ui_state_error.as_deref())
    }
}
