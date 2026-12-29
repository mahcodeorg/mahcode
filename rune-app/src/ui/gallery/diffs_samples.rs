//! Invented sample cards for the "Diffs" gallery page.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::model::diff::{DiffStats, DiffVerb, FileDiffModel, FileStatus, tool_diff_for};
use crate::ui::kit::diff::{DiffCardData, DiffCardStatus, PreparedFileDiff};

pub const LABELS: &[&str] = &[
    "Edit with marked words (replace_all)",
    "New file",
    "Patch with three files (new, deleted, renamed)",
    "Numbered hunks with hidden lines and multi-line comment",
    "Very long lines (horizontal scroll with fixed gutter)",
    "Cyrillic and emoji",
    "Running",
    "Failed (dimmed diff)",
    "Raw arguments open",
    "200 rows (Show N more lines button)",
    "No changes",
    "Narrow card (360 px)",
];

fn make_card(
    key: &str,
    tool: &str,
    args: Value,
    status: DiffCardStatus,
    output: Option<&str>,
) -> DiffCardData {
    let parsed = tool_diff_for(tool, &args).expect("gallery sample diff must parse");
    let raw_args = serde_json::to_string_pretty(&args).unwrap_or_default();
    let files = parsed
        .files
        .iter()
        .map(PreparedFileDiff::from_model)
        .collect();
    DiffCardData {
        key: key.to_owned(),
        verb: parsed.verb,
        status,
        replace_all: parsed.replace_all,
        stats: parsed.stats,
        files,
        hint_path: None,
        output: output.map(Arc::from),
        raw_args: Some(Arc::from(raw_args)),
    }
}

pub fn build_samples() -> Vec<DiffCardData> {
    let long_old = "const greeting = \"hello\"; // keep this short prefix before the edit\nlet payload = { alpha: 1, beta: 2, gamma: 3, delta: 4, epsilon: 5, zeta: 6, eta: 7, theta: 8, iota: 9, kappa: 10, lambda: 11, mu: 12, nu: 13 };";
    let long_new = "const greeting = \"hello\"; // keep this short prefix before the edit\nlet payload = { alpha: 1, beta: 222, gamma: 3, delta: 4, epsilon: 5, zeta: 6, eta: 7, theta: 8, iota: 9, kappa: 10, lambda: 11, mu: 12, nu: 13, xi: 14, omicron: 15 };";

    let numbered_patch = [
        "--- a/src/cache.rs",
        "+++ b/src/cache.rs",
        "@@ -1,4 +1,4 @@",
        " /* Multi-line block comment",
        "    spanning across lines */",
        "-const CAP: usize = 16;",
        "+const CAP: usize = 64;",
        " fn clear() {}",
        "@@ -40,3 +40,4 @@",
        " pub fn len(items: &[u8]) -> usize {",
        "+    let _ = CAP;",
        "     items.len()",
        " }",
    ]
    .join("\n");

    let three_file_patch = [
        "diff --git a/docs/guide.md b/docs/guide.md",
        "new file mode 100644",
        "--- /dev/null",
        "+++ b/docs/guide.md",
        "@@ -0,0 +1,2 @@",
        "+# Guide",
        "+Welcome to the demo.",
        "diff --git a/old_notes.txt b/old_notes.txt",
        "deleted file mode 100644",
        "--- a/old_notes.txt",
        "+++ /dev/null",
        "@@ -1,2 +0,0 @@",
        "-draft line one",
        "-draft line two",
        "diff --git a/src/a.rs b/src/b.rs",
        "rename from src/a.rs",
        "rename to src/b.rs",
        "--- a/src/a.rs",
        "+++ b/src/b.rs",
        "@@ -1,2 +1,2 @@",
        "-fn old_name() -> i32 { 1 }",
        "+fn new_name() -> i32 { 2 }",
    ]
    .join("\n");

    let two_hundred: String = (1..=200)
        .map(|i| format!("let row_{i} = {i};"))
        .collect::<Vec<_>>()
        .join("\n");

    let empty_file = PreparedFileDiff::from_model(&FileDiffModel {
        path: "src/empty.rs".to_owned(),
        status: FileStatus::Modified,
        hunks: Vec::new(),
        line_numbers: false,
        skipped_after: 0,
        stats: DiffStats::default(),
    });

    vec![
        make_card(
            "d-edit",
            "edit",
            json!({
                "path": "/home/me/projects/demo-app/src/pricing/calc.ts",
                "old_string": "export function total(price: number, tax: number): number {\n\tconst rate = 0.08;\n\treturn price * (1 + rate + tax);\n}",
                "new_string": "export function total(price: number, tax: number): number {\n\tconst rate = 0.12;\n\treturn price * (1 + rate + tax);\n}",
                "replace_all": true
            }),
            DiffCardStatus::Done,
            Some("Updated calc.ts"),
        ),
        make_card(
            "d-write",
            "write",
            json!({
                "path": "src/greet.rs",
                "content": "/// Greets a caller.\npub fn greet(name: &str) -> String {\n    format!(\"Hello, {name}!\")\n}\n"
            }),
            DiffCardStatus::Done,
            Some("Created src/greet.rs"),
        ),
        make_card(
            "d-multi",
            "patch",
            json!({ "patch": three_file_patch }),
            DiffCardStatus::Done,
            Some("Applied patch to 3 files"),
        ),
        make_card(
            "d-hunks",
            "patch",
            json!({ "path": "src/cache.rs", "patch": numbered_patch }),
            DiffCardStatus::Done,
            Some("Updated cache.rs"),
        ),
        make_card(
            "d-long",
            "edit",
            json!({ "path": "src/wide.ts", "old_string": long_old, "new_string": long_new }),
            DiffCardStatus::Done,
            Some("Updated wide.ts"),
        ),
        make_card(
            "d-unicode",
            "edit",
            json!({
                "path": "src/messages.txt",
                "old_string": "привет мир 🚀 launch\nготово ✅",
                "new_string": "привет дом 🎉 launch\nготово ✅"
            }),
            DiffCardStatus::Done,
            Some("Updated messages.txt"),
        ),
        make_card(
            "d-running",
            "edit",
            json!({
                "path": "src/worker.rs",
                "old_string": "fn tick() -> bool { false }",
                "new_string": "fn tick() -> bool { true }"
            }),
            DiffCardStatus::Running,
            None,
        ),
        make_card(
            "d-failed",
            "edit",
            json!({
                "path": "src/config.rs",
                "old_string": "const PORT: u16 = 3000;",
                "new_string": "const PORT: u16 = 8080;"
            }),
            DiffCardStatus::Failed,
            Some("old_string not found in src/config.rs"),
        ),
        make_card(
            "d-raw",
            "edit",
            json!({
                "path": "src/flags.rs",
                "old_string": "pub const DEBUG: bool = false;",
                "new_string": "pub const DEBUG: bool = true;"
            }),
            DiffCardStatus::Done,
            Some("Updated flags.rs"),
        ),
        make_card(
            "d-200",
            "write",
            json!({ "path": "src/table.js", "content": two_hundred }),
            DiffCardStatus::Done,
            Some("Wrote 200 lines"),
        ),
        DiffCardData {
            key: "d-empty".to_owned(),
            verb: DiffVerb::Edit,
            status: DiffCardStatus::Done,
            replace_all: false,
            stats: DiffStats::default(),
            files: vec![empty_file],
            hint_path: None,
            output: Some(Arc::from("No changes needed")),
            raw_args: Some(Arc::from(
                serde_json::to_string_pretty(&json!({
                    "path": "src/empty.rs",
                    "old_string": "x",
                    "new_string": "x"
                }))
                .unwrap_or_default(),
            )),
        },
        make_card(
            "d-narrow",
            "edit",
            json!({
                "path": "/home/me/work/very/long/path/to/component.tsx",
                "old_string": "export const count = 1;\nexport const mode = \"fast\";",
                "new_string": "export const count = 2;\nexport const mode = \"safe\";",
                "replace_all": true
            }),
            DiffCardStatus::Done,
            Some("Updated component.tsx"),
        ),
    ]
}
