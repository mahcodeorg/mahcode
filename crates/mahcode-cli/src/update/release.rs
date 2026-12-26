//! Fetching and verifying release assets.

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::time::Duration;

use mahcode_core::release::{asset_url, latest_release_url};
use sha2::{Digest, Sha256};

use crate::error::CliError;

pub type Body<'a> = Pin<Box<dyn Future<Output = Result<Vec<u8>, CliError>> + Send + 'a>>;

/// Downloads a URL (abstracted for tests).
pub trait Fetcher: Sync {
    fn get<'a>(&'a self, url: &'a str) -> Body<'a>;
}

pub struct HttpFetcher(reqwest::Client);

impl HttpFetcher {
    pub fn new() -> Result<Self, CliError> {
        reqwest::Client::builder()
            .user_agent("mahcode")
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(600))
            .build()
            .map(Self)
            .map_err(|e| CliError::Daemon(format!("cannot create an HTTP client: {e}")))
    }
}

impl Fetcher for HttpFetcher {
    fn get<'a>(&'a self, url: &'a str) -> Body<'a> {
        Box::pin(async move {
            let failed = |e: reqwest::Error| CliError::Daemon(format!("download of {url} failed: {e}"));
            let response = self.0.get(url).send().await.map_err(failed)?;
            let response = response.error_for_status().map_err(failed)?;
            Ok(response.bytes().await.map_err(failed)?.to_vec())
        })
    }
}

/// One published release.
pub struct Release {
    pub tag: String,
}

impl Release {
    pub async fn latest(fetcher: &dyn Fetcher) -> Result<Self, CliError> {
        let url = latest_release_url();
        let body = fetcher.get(&url).await?;
        let tag = serde_json::from_slice::<serde_json::Value>(&body)
            .ok()
            .and_then(|v| v["tag_name"].as_str().map(str::to_string))
            .filter(|tag| mahcode_core::release::parse_version(tag).is_some())
            .ok_or_else(|| CliError::Daemon(format!("no release tag in {url}")))?;
        Ok(Self { tag })
    }

    pub fn version(&self) -> &str {
        self.tag.trim_start_matches('v')
    }

    pub async fn checksums(&self, fetcher: &dyn Fetcher) -> Result<String, CliError> {
        let body = fetcher.get(&asset_url(&self.tag, "SHA256SUMS")).await?;
        Ok(String::from_utf8_lossy(&body).into_owned())
    }

    /// Download `asset` into `dir` after checking it against `sums`.
    pub async fn download(
        &self,
        fetcher: &dyn Fetcher,
        sums: &str,
        asset: &str,
        dir: &Path,
    ) -> Result<(), CliError> {
        let expected = listed_sha(sums, asset)
            .ok_or_else(|| CliError::Daemon(format!("checksum for {asset} not found in SHA256SUMS")))?;
        println!("Downloading {asset} ({})", self.tag);
        let body = fetcher.get(&asset_url(&self.tag, asset)).await?;
        let actual: String = Sha256::digest(&body)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if actual != expected {
            return Err(CliError::Daemon(format!(
                "checksum mismatch for {asset} (expected {expected}, got {actual})"
            )));
        }
        std::fs::write(dir.join(asset), body)?;
        Ok(())
    }
}

/// Checksum of `asset` in a `sha256sum` listing.
pub fn listed_sha<'a>(sums: &'a str, asset: &str) -> Option<&'a str> {
    sums.lines().find_map(|line| {
        let (sha, name) = line.split_once(char::is_whitespace)?;
        let name = name.trim_start().trim_start_matches('*');
        (name.strip_prefix("./").unwrap_or(name) == asset).then_some(sha)
    })
}

/// Run an external tool, failing with its error output.
pub fn run_tool(program: &str, args: &[&std::ffi::OsStr]) -> Result<(), CliError> {
    let out = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| CliError::Daemon(format!("failed to run `{program}`: {e}")))?;
    if out.status.success() {
        return Ok(());
    }
    Err(CliError::Daemon(format!(
        "`{program}` failed: {}",
        String::from_utf8_lossy(&out.stderr).trim()
    )))
}

pub fn unpack_tar(archive: &Path, dir: &Path) -> Result<(), CliError> {
    run_tool("tar", &["-xzf".as_ref(), archive.as_os_str(), "-C".as_ref(), dir.as_os_str()])
}

/// A downloaded binary must start before it replaces a working one.
pub fn check_runs(binary: &Path) -> Result<(), CliError> {
    run_tool(&binary.display().to_string(), &["--version".as_ref()]).map_err(|e| {
        CliError::Daemon(format!(
            "the downloaded binary does not run on this system, so nothing was changed: {e}"
        ))
    })
}
