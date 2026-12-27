//! Editing the value of the user's `PATH`, with the same care as
//! `scripts/install.ps1`: other entries stay exactly as written.

/// Windows limit of one environment variable.
const LIMIT: usize = 32767;

fn entry(text: &str, expand: &dyn Fn(&str) -> String) -> String {
    expand(text.trim().trim_matches('"'))
        .trim_end_matches('\\')
        .to_lowercase()
}

/// The value with `dir` appended, or `None` when nothing is to be written
/// (already there, or no room left).
pub fn add(value: &str, dir: &str, expand: &dyn Fn(&str) -> String) -> Option<String> {
    let wanted = entry(dir, expand);
    if value.split(';').any(|e| !e.is_empty() && entry(e, expand) == wanted) {
        return None;
    }
    let new = if value.is_empty() {
        dir.to_string()
    } else {
        format!("{};{dir}", value.trim_end_matches(';'))
    };
    (new.encode_utf16().count() < LIMIT).then_some(new)
}

/// The value without the entries for `dir`, or `None` when there are none.
pub fn remove(value: &str, dir: &str, expand: &dyn Fn(&str) -> String) -> Option<String> {
    let wanted = entry(dir, expand);
    let kept: Vec<&str> = value
        .split(';')
        .filter(|e| e.is_empty() || entry(e, expand) != wanted)
        .collect();
    (kept.len() != value.split(';').count()).then(|| kept.join(";"))
}

#[cfg(test)]
#[path = "pathvar_tests.rs"]
mod tests;
