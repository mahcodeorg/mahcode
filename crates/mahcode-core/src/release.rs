//! Published releases: where they are, which is newer, and how this copy of
//! mahcode gets updated. Shared by `mahcode update` and the daemon's check.

use std::path::Path;

/// Overrides the release source (mirrors and tests): `{base}/latest` answers
/// like GitHub's "latest release" and assets live at `{base}/download/{tag}/`.
pub const RELEASES_URL_ENV: &str = "MAHCODE_RELEASES_URL";

/// Set to `container` by the published image.
pub const INSTALL_KIND_ENV: &str = "MAHCODE_INSTALL_KIND";

const LATEST_URL: &str = "https://api.github.com/repos/mahcodeorg/mahcode/releases/latest";
const DOWNLOAD_URL: &str = "https://github.com/mahcodeorg/mahcode/releases/download";

/// Written by the Linux packages (not by `install.sh`), so that a package's
/// files are only ever changed by its package manager.
pub const PACKAGE_MARKER: &str = "/usr/lib/mahcode/package";

/// Which package manager owns this install.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageFormat {
    Deb,
    Rpm,
    /// The Arch package from the release files.
    Arch,
    /// Built from the AUR recipe.
    Aur,
}

impl PackageFormat {
    /// Contents of [`PACKAGE_MARKER`].
    fn parse(marker: &str) -> Option<Self> {
        match marker.trim() {
            "deb" => Some(Self::Deb),
            "rpm" => Some(Self::Rpm),
            "arch" => Some(Self::Arch),
            "aur" => Some(Self::Aur),
            _ => None,
        }
    }
}

/// How this binary got here, which decides how it is updated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallKind {
    /// A published release binary: `mahcode update` replaces it.
    Release,
    /// Built from a checkout.
    Source,
    /// Part of a container image.
    Container,
    /// Installed by a Linux package manager, which owns the files.
    Package(PackageFormat),
}

impl InstallKind {
    /// Kind of the running binary.
    pub fn current() -> Self {
        let in_container = ["/.dockerenv", "/run/.containerenv"]
            .iter()
            .any(|marker| Path::new(marker).exists());
        Self::detect(
            std::env::var(INSTALL_KIND_ENV).ok().as_deref(),
            std::env::current_exe().ok().as_deref(),
            in_container,
            // Set by the release workflow only.
            option_env!("MAHCODE_RELEASE_BUILD") == Some("1"),
            std::fs::read_to_string(PACKAGE_MARKER)
                .ok()
                .as_deref()
                .and_then(PackageFormat::parse),
        )
    }

    fn detect(
        declared: Option<&str>,
        exe: Option<&Path>,
        in_container: bool,
        release: bool,
        package: Option<PackageFormat>,
    ) -> Self {
        let from_image = in_container && exe.is_some_and(|exe| exe.starts_with("/usr"));
        // The marker speaks for `/usr/bin` only: another copy on the same
        // machine is updated the way it was installed. A package installed in
        // a container is still a package.
        let packaged = package.filter(|_| exe.is_some_and(|exe| exe.starts_with("/usr/bin")));
        if declared == Some("container") {
            Self::Container
        } else if let Some(format) = packaged {
            Self::Package(format)
        } else if from_image {
            Self::Container
        } else if release {
            Self::Release
        } else {
            Self::Source
        }
    }

    /// Command that updates a binary of this kind.
    pub fn update_command(self) -> &'static str {
        match self {
            Self::Release => "mahcode update",
            Self::Source => "git pull && ./deploy.sh",
            Self::Container => "docker pull ghcr.io/mahcodeorg/mahcode:latest",
            // The new package comes from the latest release page first.
            Self::Package(PackageFormat::Deb) => "sudo apt install ./mahcode_*.deb",
            Self::Package(PackageFormat::Rpm) => "sudo dnf install ./mahcode-*.rpm",
            Self::Package(PackageFormat::Arch) => "sudo pacman -U ./mahcode-*.pkg.tar.zst",
            Self::Package(PackageFormat::Aur) => "yay -S mahcode-bin",
        }
    }
}

fn base_override() -> Option<String> {
    std::env::var(RELEASES_URL_ENV)
        .ok()
        .map(|base| base.trim_end_matches('/').to_string())
        .filter(|base| !base.is_empty())
}

/// URL describing the latest release.
pub fn latest_release_url() -> String {
    base_override().map_or_else(|| LATEST_URL.to_string(), |base| format!("{base}/latest"))
}

/// URL of one asset of the release tagged `tag`.
pub fn asset_url(tag: &str, asset: &str) -> String {
    let base = base_override().map_or_else(|| DOWNLOAD_URL.to_string(), |b| format!("{b}/download"));
    format!("{base}/{tag}/{asset}")
}

/// `X.Y.Z` (optionally `v`-prefixed) as numbers.
pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let mut parts = text.trim().trim_start_matches('v').split('.');
    let mut next = || parts.next()?.parse::<u64>().ok();
    let version = (next()?, next()?, next()?);
    parts.next().is_none().then_some(version)
}

/// Whether `latest` is a later version than `current`.
pub fn is_newer(latest: &str, current: &str) -> bool {
    matches!((parse_version(latest), parse_version(current)), (Some(l), Some(c)) if l > c)
}

#[cfg(test)]
#[path = "release_tests.rs"]
mod tests;
