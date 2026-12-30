//! Paths that live on the server (`frontend/src/lib/paths.ts`): what counts as a path follows the
//! server's system, not this device's.

/// `C:\…`, `C:/…` or `\\server\share…`.
fn windows_absolute(path: &str) -> bool {
    let b = path.as_bytes();
    let drive = b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':';
    let drive = drive && matches!(b[2], b'\\' | b'/');
    let share = b.len() > 2 && b.starts_with(b"\\\\") && !matches!(b[2], b'\\' | b'/');
    drive || share
}

/// Without surrounding space and one pair of quotes ("Copy as path").
pub fn unquote(raw: &str) -> &str {
    let text = raw.trim();
    let inner = ['"', '\'']
        .iter()
        .find_map(|q| text.strip_prefix(*q)?.strip_suffix(*q));
    inner.map_or(text, str::trim)
}

/// Whether `path` is a full path on a server running `os` (`None`: not known).
pub fn is_absolute(path: &str, os: Option<&str>) -> bool {
    match os {
        Some("windows") => windows_absolute(path),
        Some(_) => path.starts_with('/'),
        None => path.starts_with('/') || windows_absolute(path),
    }
}

/// The last segment, or the path itself for a root.
pub fn base_name(path: &str) -> &str {
    let windows = windows_absolute(path) || (path.contains('\\') && !path.contains('/'));
    path.split(|c| c == '/' || (windows && c == '\\'))
        .rfind(|part| !part.is_empty())
        .unwrap_or(path)
}

/// An example folder that fits the server's system.
pub fn example_folder(os: Option<&str>) -> &'static str {
    match os {
        Some("windows") => "C:\\Users\\me\\code\\app",
        Some("macos") => "/Users/me/code/app",
        _ => "/home/me/code/app",
    }
}
