//! Workspace names in other alphabets: shown with their own letters, while the
//! folder and branch made from them stay plain ASCII, safe on every system.

use std::collections::HashSet;
use std::path::Path;

use crate::workspace_create::generate_workspace_name;
use crate::workspace_discovery::unique_slug;
use crate::workspace_launch::slugify_title;

const MAX_DISPLAY_CHARS: usize = 64;

/// Names Windows refuses for a file or folder.
const RESERVED: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

fn has_foreign_letter(text: &str) -> bool {
    text.chars().any(|c| !c.is_ascii() && c.is_alphabetic())
}

/// `raw` as a label, when it has letters outside ASCII. `None` leaves the usual
/// ASCII rules in charge.
pub(crate) fn foreign_display_name(raw: &str) -> Option<String> {
    let text = raw.trim();
    if !has_foreign_letter(text) || text.chars().any(char::is_control) {
        return None;
    }
    let cut: String = text.chars().take(MAX_DISPLAY_CHARS).collect();
    Some(cut.trim_end().to_string())
}

/// The label of a folder whose name has letters outside ASCII.
pub(crate) fn folder_display_name(path: &str) -> Option<String> {
    let base = Path::new(path).file_name()?.to_str()?;
    has_foreign_letter(base).then(|| base.to_string())
}

/// A free folder and branch name for `raw`: its ASCII words, else a generated
/// name.
pub(crate) fn safe_name(raw: &str, taken: &[String]) -> String {
    let words = slugify_title(raw).filter(|slug| slug.chars().any(|c| c.is_ascii_alphabetic()));
    let Some(mut base) = words else {
        return generate_workspace_name(taken);
    };
    if RESERVED.contains(&base.as_str()) {
        base.push_str("-ws");
    }
    let taken: HashSet<String> = taken.iter().cloned().collect();
    unique_slug(&taken, &base)
}

#[cfg(test)]
#[path = "workspace_names_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "workspace_display_names_tests.rs"]
mod row_tests;
