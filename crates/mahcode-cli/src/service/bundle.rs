//! macOS: run the daemon from a stably signed app bundle,
//! `~/Library/Application Support/mahcode/mahcode Agent.app`.
//!
//! macOS attributes privacy requests (Accessibility, Automation, …) caused by
//! MCP servers and tools the daemon spawns to the *responsible process*: the
//! launchd job's executable. TCC tracks an unbundled CLI binary poorly, and
//! its display name ("mahcode") collides with the Mac app. A bundle with its
//! own identifier (`dev.mahcode.agent`) and name ("mahcode Agent"), signed by
//! a stable identity, gets one Privacy & Security entry whose grant survives
//! updates.
//!
//! The bundle is rebuilt (copied into a staging dir, signed, then swapped in
//! with a rename so a running daemon keeps its mapped executable) only when
//! the source binary's SHA-256, the icon, the signing identity or the
//! signature validity changed — otherwise the signature stays byte-identical.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::launchd::xml_escape;
use super::{Runner, run_checked};
use crate::error::CliError;

/// Bundle identifier (and code-signing identifier) of the agent bundle.
pub const AGENT_BUNDLE_ID: &str = "dev.mahcode.agent";
/// Display name shown in System Settings → Privacy & Security.
pub const AGENT_NAME: &str = "mahcode Agent";
/// Name of the executable inside `Contents/MacOS`.
pub const AGENT_EXECUTABLE: &str = "mahcode";
const USAGE: &str = "mahcode agents run tools that control apps when you ask them to.";
const LSREGISTER: &str = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";

/// Environment lookup (`key` → value).
pub type Lookup<'a> = &'a dyn Fn(&str) -> Option<String>;

/// Signing identity for the bundle (`None` = ad-hoc).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SigningConfig {
    pub identity: Option<String>,
    pub keychain: Option<PathBuf>,
}

impl SigningConfig {
    /// First non-empty `MAHCODE_CODESIGN_IDENTITY` / `_KEYCHAIN` among the sources, in order.
    pub fn resolve(sources: &[Lookup<'_>]) -> Self {
        let pick = |key: &str| {
            sources
                .iter()
                .find_map(|lookup| lookup(key).filter(|v| !v.trim().is_empty()))
        };
        Self {
            identity: pick("MAHCODE_CODESIGN_IDENTITY"),
            keychain: pick("MAHCODE_CODESIGN_KEYCHAIN").map(PathBuf::from),
        }
    }

    /// Value recorded in the signing stamp (`ad-hoc` when unset).
    pub fn label(&self) -> String {
        self.identity
            .clone()
            .unwrap_or_else(|| "ad-hoc".to_string())
    }
}

/// Swap `staging` into `target`, moving any existing `target` aside to `old`.
/// If the second rename fails, `old` is restored back to `target`.
pub(crate) fn swap_bundle_dir(target: &Path, staging: &Path, old: &Path) -> Result<(), CliError> {
    let had_existing = target.exists();
    if had_existing {
        std::fs::rename(target, old)?;
    }
    if let Err(err) = std::fs::rename(staging, target) {
        if had_existing
            && let Err(rb_err) = std::fs::rename(old, target)
        {
            return Err(CliError::Daemon(format!(
                "failed to move {} into {}: {err}; rollback of {} failed: {rb_err}",
                staging.display(),
                target.display(),
                old.display()
            )));
        }
        return Err(err.into());
    }
    Ok(())
}

/// Result of [`AgentBundle::prepare`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    pub executable: PathBuf,
    pub rebuilt: bool,
    /// Identity used for the current signature (`None` = ad-hoc).
    pub identity: Option<String>,
}

/// Render `Contents/Info.plist`. `source_sha` ties the bundle to the copied binary.
pub fn render_info_plist(version: &str, source_sha: &str, with_icon: bool) -> String {
    let s = |v: &str| format!("<string>{}</string>", xml_escape(v));
    let icon = if with_icon {
        format!("\t<key>CFBundleIconFile</key>\n\t{}\n", s("AppIcon"))
    } else {
        String::new()
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleIdentifier</key>
	{id}
	<key>CFBundleName</key>
	{name}
	<key>CFBundleDisplayName</key>
	{name}
	<key>CFBundleExecutable</key>
	{exe}
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleShortVersionString</key>
	{version}
	<key>CFBundleVersion</key>
	{version}
{icon}	<key>LSMinimumSystemVersion</key>
	<string>13.0</string>
	<key>LSUIElement</key>
	<true/>
	<key>LSBackgroundOnly</key>
	<true/>
	<key>NSAppleEventsUsageDescription</key>
	{usage}
	<key>NSAccessibilityUsageDescription</key>
	{usage}
	<key>NSSystemAdministrationUsageDescription</key>
	{usage}
	<key>MahcodeSourceSHA256</key>
	{sha}
</dict>
</plist>
"#,
        id = s(AGENT_BUNDLE_ID),
        name = s(AGENT_NAME),
        exe = s(AGENT_EXECUTABLE),
        version = s(version),
        usage = s(USAGE),
        sha = s(source_sha),
    )
}

/// Entitlements: hardened runtime still allows sending Apple Events.
pub fn render_entitlements() -> &'static str {
    r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>com.apple.security.automation.apple-events</key>
	<true/>
</dict>
</plist>
"#
}

/// Whether the bundle must be rebuilt and re-signed.
pub fn needs_rebuild(
    existing_info: Option<&str>,
    rendered_info: &str,
    executable_present: bool,
    stamp: Option<&str>,
    wanted_stamp: &str,
    signature_valid: bool,
) -> bool {
    existing_info != Some(rendered_info)
        || !executable_present
        || stamp.map(str::trim) != Some(wanted_stamp)
        || !signature_valid
}

/// Hex SHA-256 of a file.
pub fn sha256_file(path: &Path) -> Result<String, CliError> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher)?;
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Summarise `codesign -dvv` output: `<identifier>, signed by <authority>` or `…, ad-hoc`.
pub fn describe_signature(codesign_output: &str) -> Option<String> {
    let field = |name: &str| {
        codesign_output
            .lines()
            .find_map(|l| l.strip_prefix(name).map(str::trim).map(str::to_string))
    };
    let identifier = field("Identifier=")?;
    let signer = match field("Authority=") {
        Some(authority) => format!("signed by {authority}"),
        None if codesign_output.contains("Signature=adhoc") => "ad-hoc".to_string(),
        None => "unsigned".to_string(),
    };
    Some(format!("{identifier}, {signer}"))
}

/// The agent bundle on disk plus the tools to (re)build it.
pub struct AgentBundle<'a> {
    runner: &'a dyn Runner,
    root: PathBuf,
    icon_candidates: Vec<PathBuf>,
    version: String,
}

impl<'a> AgentBundle<'a> {
    pub fn new(runner: &'a dyn Runner, root: PathBuf, icon_candidates: Vec<PathBuf>) -> Self {
        Self {
            runner,
            root,
            icon_candidates,
            version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn executable(&self) -> PathBuf {
        Self::executable_in(&self.root)
    }

    fn executable_in(root: &Path) -> PathBuf {
        root.join("Contents/MacOS").join(AGENT_EXECUTABLE)
    }

    /// True when `path` lives inside this bundle.
    pub fn contains(&self, path: &Path) -> bool {
        path.starts_with(&self.root)
    }

    /// Signing stamp, kept next to (outside) the bundle so it is not sealed.
    pub fn stamp_path(&self) -> PathBuf {
        self.root.with_extension("signing")
    }

    fn icon(&self) -> Option<&Path> {
        self.icon_candidates
            .iter()
            .map(PathBuf::as_path)
            .find(|p| p.is_file())
    }

    fn signature_valid(&self) -> bool {
        self.runner
            .run(
                "codesign",
                &["--verify", "--strict", &self.root.display().to_string()],
            )
            .is_ok_and(|o| o.ok())
    }

    /// `codesign -dvv` summary of the installed bundle.
    pub fn signature_summary(&self) -> Option<String> {
        if !self.root.is_dir() {
            return None;
        }
        let out = self
            .runner
            .run("codesign", &["-dvv", &self.root.display().to_string()])
            .ok()?;
        describe_signature(&format!("{}\n{}", out.stdout, out.stderr))
    }

    /// Ensure the bundle wraps `source`. `signing` falls back to the identity
    /// recorded at the last build when unset.
    pub fn prepare(&self, source: &Path, signing: &SigningConfig) -> Result<Prepared, CliError> {
        let stamp = std::fs::read_to_string(self.stamp_path()).ok();
        let signing = match (&signing.identity, stamp.as_deref().map(str::trim)) {
            (None, Some(previous)) if !previous.is_empty() && previous != "ad-hoc" => {
                let mut lines = previous.lines();
                SigningConfig {
                    identity: lines.next().map(str::to_string),
                    keychain: lines.next().map(PathBuf::from),
                }
            }
            _ => signing.clone(),
        };
        let wanted_stamp = stamp_text(&signing);
        let executable = self.executable();
        if self.contains(source) {
            // Nothing to copy from; keep the bundle as is.
            return Ok(Prepared {
                executable,
                rebuilt: false,
                identity: signing.identity,
            });
        }
        let sha = sha256_file(source)?;
        let icon = self.icon();
        let info = render_info_plist(&self.version, &sha, icon.is_some());
        let existing = std::fs::read_to_string(self.root.join("Contents/Info.plist")).ok();
        let rebuild = needs_rebuild(
            existing.as_deref(),
            &info,
            executable.is_file(),
            stamp.as_deref(),
            wanted_stamp.trim(),
            self.root.is_dir() && self.signature_valid(),
        );
        if rebuild {
            self.build(source, &info, icon, &signing)?;
            std::fs::write(self.stamp_path(), &wanted_stamp)?;
        }
        Ok(Prepared {
            executable,
            rebuilt: rebuild,
            identity: signing.identity,
        })
    }

    fn build(
        &self,
        source: &Path,
        info: &str,
        icon: Option<&Path>,
        signing: &SigningConfig,
    ) -> Result<(), CliError> {
        let parent = self
            .root
            .parent()
            .ok_or_else(|| CliError::Daemon("agent bundle has no parent dir".into()))?;
        std::fs::create_dir_all(parent)?;
        let staging = self.root.with_extension("app.staging");
        let _ = std::fs::remove_dir_all(&staging);
        std::fs::create_dir_all(staging.join("Contents/MacOS"))?;
        std::fs::create_dir_all(staging.join("Contents/Resources"))?;
        std::fs::write(staging.join("Contents/Info.plist"), info)?;
        std::fs::write(staging.join("Contents/PkgInfo"), "APPL????")?;
        let exe = Self::executable_in(&staging);
        std::fs::copy(source, &exe)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755))?;
        }
        if let Some(icon) = icon {
            std::fs::copy(icon, staging.join("Contents/Resources/AppIcon.icns"))?;
        }
        let entitlements = parent.join(".mahcode-agent-entitlements.plist");
        std::fs::write(&entitlements, render_entitlements())?;
        let signed = self.sign(&staging, &entitlements, signing);
        let _ = std::fs::remove_file(&entitlements);
        if let Err(e) = signed {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(e);
        }
        // Swap in with renames: a running daemon keeps its open executable.
        let old = self.root.with_extension("app.old");
        let _ = std::fs::remove_dir_all(&old);
        swap_bundle_dir(&self.root, &staging, &old)?;
        let _ = std::fs::remove_dir_all(&old);
        let root = self.root.display().to_string();
        let _ = self.runner.run(LSREGISTER, &["-f", &root]);
        Ok(())
    }

    fn sign(
        &self,
        bundle: &Path,
        entitlements: &Path,
        signing: &SigningConfig,
    ) -> Result<(), CliError> {
        let bundle = bundle.display().to_string();
        let entitlements = entitlements.display().to_string();
        let identity = signing.identity.as_deref().unwrap_or("-");
        let mut args = vec![
            "--force",
            "--options",
            "runtime",
            "--timestamp=none",
            "--entitlements",
            &entitlements,
        ];
        let keychain = signing
            .keychain
            .as_ref()
            .filter(|k| k.is_file() && signing.identity.is_some())
            .map(|k| k.display().to_string());
        if let Some(kc) = &keychain {
            self.unlock(Path::new(kc));
            args.extend(["--keychain", kc.as_str()]);
        }
        args.extend(["-s", identity, &bundle]);
        run_checked(self.runner, "codesign", &args)?;
        run_checked(self.runner, "codesign", &["--verify", "--strict", &bundle])?;
        Ok(())
    }

    /// Unlock the signing keychain with the `kc-pass` file next to it (never printed).
    fn unlock(&self, keychain: &Path) {
        let pass = keychain
            .parent()
            .map(|d| d.join("kc-pass"))
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|p| p.trim().to_string())
            .unwrap_or_default();
        let kc = keychain.display().to_string();
        let _ = self
            .runner
            .run("security", &["unlock-keychain", "-p", &pass, &kc]);
    }
}

fn stamp_text(signing: &SigningConfig) -> String {
    match (&signing.identity, &signing.keychain) {
        (Some(id), Some(kc)) => format!("{id}\n{}\n", kc.display()),
        _ => format!("{}\n", signing.label()),
    }
}

#[cfg(test)]
#[path = "bundle_tests.rs"]
mod tests;
