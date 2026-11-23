//! The MV3 extension ships inside the binary; `mahcode browser install`
//! writes it to `<config>/browser-extension` for "Load unpacked".

use std::path::{Path, PathBuf};

#[derive(rust_embed::RustEmbed)]
#[folder = "extension"]
struct ExtensionAssets;

/// Where the unpacked extension lives.
pub fn extension_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("browser-extension")
}

/// `version` from the bundled `manifest.json`.
pub fn bundled_version() -> String {
    manifest_version(ExtensionAssets::get("manifest.json").map(|f| f.data.into_owned()))
}

/// `version` from the extracted `manifest.json`, if any.
pub fn installed_version(dir: &Path) -> Option<String> {
    std::fs::read(dir.join("manifest.json")).ok().map(|bytes| manifest_version(Some(bytes)))
}

fn manifest_version(bytes: Option<Vec<u8>>) -> String {
    bytes
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|m| m["version"].as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// Replace `dir` with the bundled extension; returns the file count.
pub fn extract(dir: &Path) -> std::io::Result<usize> {
    if dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    let mut count = 0;
    for name in ExtensionAssets::iter() {
        let Some(file) = ExtensionAssets::get(&name) else { continue };
        let target = dir.join(name.as_ref());
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(target, file.data)?;
        count += 1;
    }
    Ok(count)
}
