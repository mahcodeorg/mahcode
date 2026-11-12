//! Startup resolution of credentials from `*_FILE` paths or the environment.
//!
//! Environment variables of a long-running daemon are readable by any process
//! running as the same uid (`/proc/<pid>/environ` on Linux), so deployments
//! should hand credentials to the daemon as files instead. For every
//! credential-shaped name `X` (see [`crate::env_scrub::is_sensitive_env_name`],
//! e.g. `MAHCODE_API_TOKEN`, `WIRELLM_API_KEY`, `OPENAI_API_KEY`,
//! `<NAME>_API_KEY`), a variable `X_FILE` naming a file takes precedence over
//! `X` itself.
//!
//! Rules:
//! - the file content is trimmed of trailing whitespace / newlines;
//! - an empty file is an error;
//! - a configured file that is missing or unreadable is an error naming the
//!   variable and path (never any secret content);
//! - values are never logged and never written back into the process
//!   environment.
//!
//! The daemon resolves everything once at startup (before dropping
//! privileges, see `mahcode-cli`'s `privilege` module) and installs the result
//! with [`install`]. Later lookups go through [`get`].

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::env_scrub::is_sensitive_env_name;

/// Suffix marking a variable that names a file holding the secret.
pub const FILE_SUFFIX: &str = "_FILE";

/// Errors raised while resolving secrets. Messages never contain secret
/// values, only variable names and file paths.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SecretError {
    /// The configured file could not be read.
    #[error("cannot read secret file {path} (from {var}): {reason}")]
    Unreadable {
        var: String,
        path: PathBuf,
        reason: String,
    },
    /// The configured file is empty (after trimming).
    #[error("secret file {path} (from {var}) is empty")]
    Empty { var: String, path: PathBuf },
    /// The `X_FILE` variable is set but empty.
    #[error("{var} is set but empty; expected a file path")]
    EmptyPath { var: String },
}

/// Where a resolved secret came from (useful for non-secret diagnostics).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretSource {
    File,
    Env,
}

/// Resolved credentials keyed by their canonical variable name
/// (e.g. `MAHCODE_API_TOKEN`, without `_FILE`).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secrets {
    values: BTreeMap<String, (String, SecretSource)>,
}

impl fmt::Debug for Secrets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<_> = self
            .values
            .iter()
            .map(|(name, (_, source))| (name.as_str(), *source))
            .collect();
        f.debug_struct("Secrets")
            .field("names", &names)
            .finish_non_exhaustive()
    }
}

impl Secrets {
    /// Resolves secrets from the current process environment, reading
    /// `X_FILE` files from disk.
    ///
    /// # Errors
    /// See [`SecretError`].
    pub fn from_process_env() -> Result<Self, SecretError> {
        let vars = std::env::vars_os()
            .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)));
        Self::resolve(vars, |path| std::fs::read_to_string(path))
    }

    /// Pure resolver over an explicit variable list and file reader.
    ///
    /// # Errors
    /// See [`SecretError`].
    pub fn resolve<I, R>(vars: I, read_file: R) -> Result<Self, SecretError>
    where
        I: IntoIterator<Item = (String, String)>,
        R: Fn(&Path) -> std::io::Result<String>,
    {
        let mut values = BTreeMap::new();
        let mut files = Vec::new();
        for (key, value) in vars {
            if let Some(name) = secret_name_for_file_var(&key) {
                files.push((key, name, value));
            } else if is_sensitive_env_name(&key) && !value.is_empty() {
                values.entry(key).or_insert((value, SecretSource::Env));
            }
        }
        for (var, name, raw_path) in files {
            let value = read_secret_file(&var, &raw_path, &read_file)?;
            values.insert(name, (value, SecretSource::File));
        }
        Ok(Self { values })
    }

    /// Returns the resolved value for `name`, if any.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(|(value, _)| value.as_str())
    }

    /// Returns where `name` was resolved from, if it was.
    #[must_use]
    pub fn source(&self, name: &str) -> Option<SecretSource> {
        self.values.get(name).map(|(_, source)| *source)
    }

    /// Names (not values) of all resolved secrets.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.values.keys().map(String::as_str)
    }
}

/// Maps `X_FILE` to `X` when `X` is a credential-shaped name.
#[must_use]
pub fn secret_name_for_file_var(var: &str) -> Option<String> {
    let name = var.strip_suffix(FILE_SUFFIX)?;
    (!name.is_empty() && is_sensitive_env_name(name)).then(|| name.to_string())
}

fn read_secret_file<R>(var: &str, raw_path: &str, read_file: &R) -> Result<String, SecretError>
where
    R: Fn(&Path) -> std::io::Result<String>,
{
    let trimmed_path = raw_path.trim();
    if trimmed_path.is_empty() {
        return Err(SecretError::EmptyPath {
            var: var.to_string(),
        });
    }
    let path = PathBuf::from(trimmed_path);
    let content = read_file(&path).map_err(|error| SecretError::Unreadable {
        var: var.to_string(),
        path: path.clone(),
        // Only the error kind: io error messages never carry file content,
        // but keep the message minimal anyway.
        reason: error.kind().to_string(),
    })?;
    let value = content.trim_end();
    if value.trim_start().is_empty() {
        return Err(SecretError::Empty {
            var: var.to_string(),
            path,
        });
    }
    Ok(value.to_string())
}

static INSTALLED: OnceLock<Secrets> = OnceLock::new();

/// Installs the startup-resolved secrets for the process. Only the first
/// call wins; returns `false` if secrets were already installed.
pub fn install(secrets: Secrets) -> bool {
    INSTALLED.set(secrets).is_ok()
}

/// Looks up a secret by canonical name.
///
/// When secrets were [`install`]ed at startup, the installed value wins
/// (file-backed values take precedence over env values there). Otherwise —
/// or for names that are not credential-shaped, e.g. `<PROVIDER>_KEY` — this
/// falls back to the plain environment variable so non-daemon entry points
/// and tests keep working.
#[must_use]
pub fn get(name: &str) -> Option<String> {
    if let Some(value) = INSTALLED.get().and_then(|secrets| secrets.get(name)) {
        return Some(value.to_string());
    }
    std::env::var(name).ok()
}

/// Resolves a single secret (`NAME_FILE` over `NAME`) directly from the
/// process environment, for short-lived client commands that do not
/// [`install`] a store.
///
/// # Errors
/// See [`SecretError`].
pub fn resolve_one(name: &str) -> Result<Option<String>, SecretError> {
    if let Some(value) = INSTALLED.get().and_then(|secrets| secrets.get(name)) {
        return Ok(Some(value.to_string()));
    }
    let file_var = format!("{name}{FILE_SUFFIX}");
    if let Ok(raw_path) = std::env::var(&file_var) {
        return read_secret_file(&file_var, &raw_path, &|path: &Path| {
            std::fs::read_to_string(path)
        })
        .map(Some);
    }
    Ok(std::env::var(name).ok().filter(|value| !value.is_empty()))
}

#[cfg(test)]
#[path = "secrets_tests.rs"]
mod secrets_tests;
