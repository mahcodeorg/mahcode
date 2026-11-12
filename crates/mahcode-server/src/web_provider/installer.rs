use std::io::Read;
use std::path::{Path, PathBuf};

use mahcode_core::ScrubSensitiveEnv;
use sha2::{Digest, Sha256};

pub(super) const VERSION: &str = "4.10.3";
const MAX_ARCHIVE: usize = 256 * 1024 * 1024;
const RELEASE: &str = "https://github.com/dondai44423/donsetch/releases/download/v4.10.3";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Target {
    pub(super) asset: &'static str,
    pub(super) digest: &'static str,
    pub(super) executable: &'static str,
}

fn target() -> Result<Target, String> {
    target_for(std::env::consts::OS, std::env::consts::ARCH)
}

pub(super) fn target_for(os: &str, arch: &str) -> Result<Target, String> {
    let target = match (os, arch) {
        ("macos", "aarch64") => Target {
            asset: "donsetch-darwin-arm64.tar.gz",
            digest: "ca363c0d43ed9eddd1a8fa19f4382ff3341232bf232b4e4159ec1f472fb83bea",
            executable: "donsetch",
        },
        ("macos", "x86_64") => Target {
            asset: "donsetch-darwin-x64.tar.gz",
            digest: "16ed5b479fd43164af2e1464c3caab5f61dc4aa7349499662950687ef7188a93",
            executable: "donsetch",
        },
        ("linux", "aarch64") => Target {
            asset: "donsetch-linux-arm64.tar.gz",
            digest: "6c5ae05709d4b08930629fd2aa3bb5f345c2ed3d2709ba92c212718c28913ce8",
            executable: "donsetch",
        },
        ("linux", "x86_64") => Target {
            asset: "donsetch-linux-x64.tar.gz",
            digest: "400d56b2cb252587634c782923cfd3c4910024fdbf85189c42f97611e98be395",
            executable: "donsetch",
        },
        ("windows", "x86_64") => Target {
            asset: "donsetch-win32-x64.tar.gz",
            digest: "d11643d6f27da07b464ff510500d4e0c25b53b8732bd29749b23d5fc17e4e1e3",
            executable: "donsetch.exe",
        },
        _ => {
            return Err(format!(
                "DonSeTch {VERSION} is unsupported on this platform"
            ));
        }
    };
    Ok(target)
}

pub(super) async fn ensure_installed(data_dir: &Path) -> Result<PathBuf, String> {
    let target = target()?;
    let root = data_dir.join("providers").join("donsetch").join(VERSION);
    let binary = root.join(target.executable);
    if verified_binary(&binary).await {
        return Ok(binary);
    }

    tokio::fs::create_dir_all(root.parent().ok_or("invalid provider directory")?)
        .await
        .map_err(|_| "could not create DonSeTch provider directory")?;
    let url = format!("{RELEASE}/{}", target.asset);
    let redirect_policy = reqwest::redirect::Policy::custom(|attempt| {
        let allowed = attempt.previous().len() < 5
            && matches!(
                attempt.url().host_str(),
                Some(
                    "github.com"
                        | "release-assets.githubusercontent.com"
                        | "objects.githubusercontent.com"
                )
            );
        if allowed {
            attempt.follow()
        } else {
            attempt.stop()
        }
    });
    let response = reqwest::Client::builder()
        .redirect(redirect_policy)
        .timeout(std::time::Duration::from_secs(90))
        .build()
        .map_err(|_| "could not initialize release downloader")?
        .get(url)
        .send()
        .await
        .map_err(|_| "could not download pinned DonSeTch release")?;
    if !response.status().is_success() {
        return Err("pinned DonSeTch release download failed".into());
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAX_ARCHIVE as u64)
    {
        return Err("DonSeTch archive exceeds size limit".into());
    }
    let mut stream = response.bytes_stream();
    let mut bytes = Vec::new();
    use futures_util::StreamExt;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| "could not read DonSeTch release archive")?;
        if bytes.len().saturating_add(chunk.len()) > MAX_ARCHIVE {
            return Err("DonSeTch archive exceeds size limit".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    if !verify_digest(&bytes, target.digest) {
        return Err("DonSeTch release checksum did not match pinned digest".into());
    }

    let entries = extract_allowlisted(&bytes, target)?;
    let staging = root.with_extension(format!("install-{}", uuid::Uuid::new_v4()));
    tokio::fs::create_dir(&staging)
        .await
        .map_err(|_| "could not create DonSeTch staging directory")?;
    let result = async {
        for (name, content) in entries {
            let path = staging.join(&name);
            tokio::fs::write(&path, content)
                .await
                .map_err(|_| "could not write staged DonSeTch file")?;
            #[cfg(unix)]
            if name == target.executable {
                use std::os::unix::fs::PermissionsExt;
                tokio::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .await
                    .map_err(|_| "could not set DonSeTch executable permissions")?;
            }
        }
        let staged_binary = staging.join(target.executable);
        let mut version_command = tokio::process::Command::new(&staged_binary);
        version_command.scrub_sensitive_env().arg("--version");
        configure_library_path(&mut version_command, &staged_binary);
        let output = version_command
            .output()
            .await
            .map_err(|_| "staged DonSeTch binary failed to start")?;
        let version_output = format!(
            "{} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        if !output.status.success() || !version_output.contains(VERSION) {
            return Err("staged DonSeTch binary did not confirm version 4.10.3".into());
        }
        if root.exists() {
            tokio::fs::remove_dir_all(&root)
                .await
                .map_err(|_| "could not replace invalid DonSeTch installation")?;
        }
        tokio::fs::rename(&staging, &root)
            .await
            .map_err(|_| "could not atomically install DonSeTch")?;
        Ok(binary.clone())
    }
    .await;
    if result.is_err() {
        let _ = tokio::fs::remove_dir_all(&staging).await;
    }
    result
}

pub(super) fn verify_digest(bytes: &[u8], expected: &str) -> bool {
    format!("{:x}", Sha256::digest(bytes)) == expected
}

async fn verified_binary(path: &Path) -> bool {
    let mut version_command = tokio::process::Command::new(path);
    version_command.scrub_sensitive_env().arg("--version");
    configure_library_path(&mut version_command, path);
    let Ok(output) = version_command.output().await else {
        return false;
    };
    output.status.success()
        && format!(
            "{} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
        .contains(VERSION)
}

pub(super) fn configure_library_path(command: &mut tokio::process::Command, binary: &Path) {
    #[cfg(target_os = "macos")]
    let variable = "DYLD_LIBRARY_PATH";
    #[cfg(target_os = "linux")]
    let variable = "LD_LIBRARY_PATH";
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let variable = "PATH";
    let Some(parent) = binary.parent() else {
        return;
    };
    let mut paths = vec![parent.to_path_buf()];
    if let Some(existing) = std::env::var_os(variable) {
        paths.extend(std::env::split_paths(&existing));
    }
    if let Ok(joined) = std::env::join_paths(paths) {
        command.env(variable, joined);
    }
}

pub(super) fn extract_allowlisted(
    archive: &[u8],
    target: Target,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let decoder = flate2::read::GzDecoder::new(archive);
    let mut tar = Vec::new();
    decoder
        .take((MAX_ARCHIVE + 1) as u64)
        .read_to_end(&mut tar)
        .map_err(|_| "invalid compressed DonSeTch archive")?;
    if tar.len() > MAX_ARCHIVE {
        return Err("expanded DonSeTch archive exceeds size limit".into());
    }
    let mut files = Vec::new();
    let mut offset = 0;
    while offset + 512 <= tar.len() {
        let header = &tar[offset..offset + 512];
        if header.iter().all(|byte| *byte == 0) {
            break;
        }
        let name = tar_name(header)?;
        let size = octal(&header[124..136])?;
        let kind = header[156];
        let end = offset
            .checked_add(512)
            .and_then(|v| v.checked_add(size))
            .ok_or("invalid tar entry size")?;
        if end > tar.len() {
            return Err("truncated DonSeTch archive entry".into());
        }
        if kind == 0 || kind == b'0' {
            let permitted = name == target.executable
                || name == "libonnxruntime.dylib"
                || name == "libonnxruntime.so"
                || name == "onnxruntime.dll";
            if !permitted
                || name.contains('/')
                || name.contains('\\')
                || name == "."
                || name == ".."
            {
                return Err("DonSeTch archive contains an unexpected path".into());
            }
            if files
                .iter()
                .any(|(seen, _): &(String, Vec<u8>)| seen == &name)
            {
                return Err("DonSeTch archive contains duplicate files".into());
            }
            files.push((name, tar[offset + 512..end].to_vec()));
        } else if kind != b'5' {
            return Err("DonSeTch archive contains an unsupported entry type".into());
        } else if !name.is_empty() && !name.ends_with('/') {
            return Err("DonSeTch archive contains an unsafe directory".into());
        }
        offset = end + ((512 - size % 512) % 512);
    }
    if !files.iter().any(|(name, _)| name == target.executable) {
        return Err("DonSeTch archive omitted its executable".into());
    }
    Ok(files)
}

fn tar_name(header: &[u8]) -> Result<String, String> {
    let name = c_string(&header[..100]);
    let prefix = c_string(&header[345..500]);
    let full = if prefix.is_empty() {
        name
    } else {
        format!("{prefix}/{name}")
    };
    if full.bytes().any(|b| b == 0 || b < 0x20) {
        return Err("invalid path in DonSeTch archive".into());
    }
    Ok(full)
}

fn c_string(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

fn octal(bytes: &[u8]) -> Result<usize, String> {
    let text = c_string(bytes).trim().to_owned();
    if text.is_empty() {
        return Ok(0);
    }
    usize::from_str_radix(text.trim_start_matches('0'), 8).or_else(|_| {
        if text.chars().all(|c| c == '0') {
            Ok(0)
        } else {
            Err("invalid tar size".into())
        }
    })
}
