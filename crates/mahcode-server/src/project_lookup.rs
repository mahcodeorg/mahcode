//! Directory-based project lookup that sees through symlinks.

use std::path::Path;

use crate::db::{Database, ProjectRecord};
use crate::error::ServerError;

impl Database {
    /// The project registered for `directory`: an exact path match, otherwise
    /// the oldest one whose stored path resolves to the same directory.
    pub(crate) fn find_project_by_directory(
        &self,
        directory: &str,
    ) -> Result<Option<ProjectRecord>, ServerError> {
        if let Some(project) = self.get_project_by_path(directory)? {
            return Ok(Some(project));
        }
        let Ok(target) = std::fs::canonicalize(directory) else {
            return Ok(None);
        };
        // `list_projects` is oldest first and releases the DB lock on return,
        // so no lock is held while the filesystem is read.
        Ok(self.list_projects()?.into_iter().find(|project| {
            std::fs::canonicalize(Path::new(&project.path)).is_ok_and(|path| path == target)
        }))
    }
}

#[cfg(test)]
#[path = "project_lookup_tests.rs"]
mod tests;
