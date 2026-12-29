//! Parser for the `*** Begin Patch` / `*** Update File:` envelope format (no line numbers).

use super::lines::Hunk;
use super::patch::{FileStatus, PatchFile, fix_counts, push_line};

fn blank_hunk() -> Hunk {
    Hunk {
        old_start: 0,
        old_lines: 0,
        new_start: 0,
        new_lines: 0,
        lines: Vec::new(),
        skipped_before: None,
    }
}

pub(super) fn parse_envelope(text: &str) -> Vec<PatchFile> {
    let mut files: Vec<PatchFile> = Vec::new();
    let mut has_hunk = false;
    for raw in text.split('\n') {
        if let Some((status, path)) = parse_envelope_op(raw) {
            files.push(PatchFile {
                old_path: (status != FileStatus::Added).then(|| path.to_owned()),
                new_path: (status != FileStatus::Deleted).then(|| path.to_owned()),
                status,
                hunks: Vec::new(),
                line_numbers: false,
            });
            has_hunk = false;
            continue;
        }
        let Some(file) = files.last_mut() else {
            continue;
        };
        if let Some(dest) = raw.strip_prefix("*** Move to: ") {
            let dest = dest.trim();
            if !dest.is_empty() {
                file.new_path = Some(dest.to_owned());
                file.status = FileStatus::Renamed;
            }
            continue;
        }
        if raw.starts_with("***") {
            continue; // End Patch / End of File
        }
        if raw.starts_with("@@") {
            file.hunks.push(blank_hunk());
            has_hunk = true;
            continue;
        }
        if !has_hunk {
            file.hunks.push(blank_hunk());
            has_hunk = true;
        }
        let (mut dummy_old, mut dummy_new) = (0, 0);
        if let Some(hunk) = file.hunks.last_mut() {
            push_line(hunk, raw, &mut dummy_old, &mut dummy_new);
        }
    }
    for file in &mut files {
        file.hunks.retain(|h| !h.lines.is_empty());
        for hunk in &mut file.hunks {
            fix_counts(hunk, false);
        }
    }
    files
}

fn parse_envelope_op(raw: &str) -> Option<(FileStatus, &str)> {
    let (status, rest) = if let Some(r) = raw.strip_prefix("*** Update File: ") {
        (FileStatus::Modified, r)
    } else if let Some(r) = raw.strip_prefix("*** Add File: ") {
        (FileStatus::Added, r)
    } else {
        let r = raw.strip_prefix("*** Delete File: ")?;
        (FileStatus::Deleted, r)
    };
    let path = rest.trim();
    (!path.is_empty()).then_some((status, path))
}
