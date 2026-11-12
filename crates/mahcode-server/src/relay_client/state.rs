//! Persistent relay files under `<data_dir>/relay/` (design §6.1).
//!
//! Directory mode 0700, files 0600. Secrets are never logged.

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// `state.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayStateFile {
    /// Relay base URL (`https://…`).
    pub relay_url: String,
    /// Machine id assigned by the relay.
    pub machine_id: String,
    /// Machine label.
    pub machine_name: String,
    /// Start the tunnel on daemon start.
    pub enabled: bool,
}

/// Accessor for the relay directory.
#[derive(Clone, Debug)]
pub struct RelayFiles {
    dir: PathBuf,
}

fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    std::fs::rename(&tmp, path)
}

impl RelayFiles {
    /// Files under `dir`.
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The relay directory.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn ensure_dir(&self) -> io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&self.dir, std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }

    /// The daemon static private key, if created.
    pub fn static_key(&self) -> Option<[u8; 32]> {
        std::fs::read(self.dir.join("static_key"))
            .ok()?
            .try_into()
            .ok()
    }

    /// Load the static key or create it.
    pub fn load_or_create_static_key(&self) -> io::Result<[u8; 32]> {
        if let Some(key) = self.static_key() {
            return Ok(key);
        }
        self.ensure_dir()?;
        let key = crate::relay_proto::noise::generate_private_key();
        write_private(&self.dir.join("static_key"), &key)?;
        Ok(key)
    }

    /// Stored machine secret.
    pub fn machine_secret(&self) -> Option<String> {
        let text = std::fs::read_to_string(self.dir.join("machine_secret")).ok()?;
        let secret = text.trim().to_string();
        (!secret.is_empty()).then_some(secret)
    }

    /// Persist the machine secret.
    pub fn save_machine_secret(&self, secret: &str) -> io::Result<()> {
        self.ensure_dir()?;
        write_private(
            &self.dir.join("machine_secret"),
            format!("{secret}\n").as_bytes(),
        )
    }

    /// Load `state.json`.
    pub fn state(&self) -> Option<RelayStateFile> {
        serde_json::from_slice(&std::fs::read(self.dir.join("state.json")).ok()?).ok()
    }

    /// Persist `state.json`.
    pub fn save_state(&self, state: &RelayStateFile) -> io::Result<()> {
        self.ensure_dir()?;
        let json = serde_json::to_vec_pretty(state).map_err(io::Error::other)?;
        write_private(&self.dir.join("state.json"), &json)
    }

    /// Delete the whole relay directory (`disconnect --forget`).
    pub fn remove_all(&self) -> io::Result<()> {
        match std::fs::remove_dir_all(&self.dir) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}
