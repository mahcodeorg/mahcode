//! `mahcode browser install|uninstall`: register the native messaging host
//! with every Chromium-family browser present on this machine.
//!
//! Chrome launches `path` from the manifest with the extension origin as its
//! only argument, so `path` is the mahcode binary itself and `main` routes a
//! leading `chrome-extension://` argument to host mode.

use std::path::{Path, PathBuf};

use serde_json::json;

use crate::protocol::{NATIVE_HOST_NAME, extension_origin};

/// A browser profile root and the human name used in reports.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserRoot {
    pub name: &'static str,
    /// Directory whose existence means the browser is installed.
    pub root: PathBuf,
}

impl BrowserRoot {
    /// `NativeMessagingHosts` directory for this browser.
    pub fn hosts_dir(&self) -> PathBuf {
        self.root.join("NativeMessagingHosts")
    }

    /// Manifest path for the mahcode host.
    pub fn manifest_path(&self) -> PathBuf {
        self.hosts_dir().join(format!("{NATIVE_HOST_NAME}.json"))
    }
}

/// Known Chromium-family profile roots under `home`, for this OS.
pub fn browser_roots(home: &Path) -> Vec<BrowserRoot> {
    let (base, entries): (PathBuf, &[(&str, &str)]) = if cfg!(target_os = "macos") {
        (
            home.join("Library/Application Support"),
            &[
                ("Google Chrome", "Google/Chrome"),
                ("Google Chrome Beta", "Google/Chrome Beta"),
                ("Google Chrome Canary", "Google/Chrome Canary"),
                ("Chromium", "Chromium"),
                ("Brave", "BraveSoftware/Brave-Browser"),
                ("Microsoft Edge", "Microsoft Edge"),
                ("Arc", "Arc/User Data"),
                ("Vivaldi", "Vivaldi"),
                ("Opera", "com.operasoftware.Opera"),
            ],
        )
    } else {
        (
            home.join(".config"),
            &[
                ("Google Chrome", "google-chrome"),
                ("Google Chrome Beta", "google-chrome-beta"),
                ("Chromium", "chromium"),
                ("Brave", "BraveSoftware/Brave-Browser"),
                ("Microsoft Edge", "microsoft-edge"),
                ("Vivaldi", "vivaldi"),
            ],
        )
    };
    entries
        .iter()
        .map(|(name, rel)| BrowserRoot { name, root: base.join(rel) })
        .collect()
}

/// The manifest JSON pointing at `binary`.
pub fn manifest_json(binary: &Path) -> String {
    let manifest = json!({
        "name": NATIVE_HOST_NAME,
        "description": "mahcode browser control",
        "path": binary.to_string_lossy(),
        "type": "stdio",
        "allowed_origins": [extension_origin()],
    });
    serde_json::to_string_pretty(&manifest).expect("manifest is serializable")
}

/// Outcome of installing into one browser.
#[derive(Clone, Debug, PartialEq)]
pub struct InstallReport {
    pub browser: &'static str,
    pub manifest: PathBuf,
    pub result: Result<(), String>,
}

/// Write the manifest for every installed browser (one whose profile root
/// exists). Browsers that are not installed are skipped silently.
pub fn install(home: &Path, binary: &Path) -> Vec<InstallReport> {
    let body = manifest_json(binary);
    browser_roots(home)
        .into_iter()
        .filter(|b| b.root.is_dir())
        .map(|b| {
            let manifest = b.manifest_path();
            let result = std::fs::create_dir_all(b.hosts_dir())
                .and_then(|()| std::fs::write(&manifest, &body))
                .map_err(|e| e.to_string());
            InstallReport { browser: b.name, manifest, result }
        })
        .collect()
}

/// Remove the manifest from every browser; returns the removed paths.
pub fn uninstall(home: &Path) -> Vec<PathBuf> {
    browser_roots(home)
        .into_iter()
        .map(|b| b.manifest_path())
        .filter(|path| std::fs::remove_file(path).is_ok())
        .collect()
}

/// Manifest state for one installed browser, for `doctor`.
#[derive(Clone, Debug, PartialEq)]
pub enum ManifestState {
    Missing,
    /// Present and pointing at this binary with our extension origin.
    Ok,
    /// Present but stale (other binary path or origin).
    Stale(String),
}

pub fn manifest_state(browser: &BrowserRoot, binary: &Path) -> ManifestState {
    let Ok(text) = std::fs::read_to_string(browser.manifest_path()) else {
        return ManifestState::Missing;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return ManifestState::Stale("manifest is not valid JSON".into());
    };
    let path = value["path"].as_str().unwrap_or_default();
    if Path::new(path) != binary {
        return ManifestState::Stale(format!("points at {path}"));
    }
    let origin = extension_origin();
    let allowed = value["allowed_origins"]
        .as_array()
        .is_some_and(|origins| origins.iter().any(|o| o.as_str() == Some(origin.as_str())));
    if !allowed {
        return ManifestState::Stale("does not allow the mahcode extension".into());
    }
    ManifestState::Ok
}
