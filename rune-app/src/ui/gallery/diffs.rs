//! Gallery page "Diffs": every diff card state on invented data.

use std::collections::HashSet;

use rune::{Cx, El, ScrollSpec, col, row, text};
use serde_json::{Value, json};

use crate::model::diff::{DiffStats, DiffVerb, FileDiffModel, FileStatus, tool_diff_for};
use crate::ui::kit::diff::{
    DiffCardData, DiffCardStatus, DiffCardView, PreparedFileDiff, diff_card,
};
use crate::ui::kit::{Theme, size, space};

/// State for the interactive Diffs gallery page.
pub struct DiffsSamples {
    pub cards: Vec<DiffCardData>,
    pub closed: HashSet<usize>,
    pub raw_open: HashSet<usize>,
    pub show_all: HashSet<(usize, usize)>,
}

impl Default for DiffsSamples {
    fn default() -> Self {
        Self::new()
    }
}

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
        output: output.map(str::to_owned),
        raw_args,
    }
}

impl DiffsSamples {
    pub fn new() -> DiffsSamples {
        let mut raw_open = HashSet::new();
        // Index 8 is the "Raw open" sample.
        raw_open.insert(8);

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

        let cards = vec![
            // 0: Edit with marked words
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
            // 1: New file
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
            // 2: Patch with three files (new, deleted, renamed)
            make_card(
                "d-multi",
                "patch",
                json!({ "patch": three_file_patch }),
                DiffCardStatus::Done,
                Some("Applied patch to 3 files"),
            ),
            // 3: Numbered hunks with hidden lines
            make_card(
                "d-hunks",
                "patch",
                json!({ "path": "src/cache.rs", "patch": numbered_patch }),
                DiffCardStatus::Done,
                Some("Updated cache.rs"),
            ),
            // 4: Very long lines
            make_card(
                "d-long",
                "edit",
                json!({
                    "path": "src/wide.ts",
                    "old_string": long_old,
                    "new_string": long_new
                }),
                DiffCardStatus::Done,
                Some("Updated wide.ts"),
            ),
            // 5: Cyrillic and emoji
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
            // 6: Running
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
            // 7: Failed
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
            // 8: Raw open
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
            // 9: 200 rows with the button
            make_card(
                "d-200",
                "write",
                json!({
                    "path": "src/table.js",
                    "content": two_hundred
                }),
                DiffCardStatus::Done,
                Some("Wrote 200 lines"),
            ),
            // 10: No changes
            DiffCardData {
                key: "d-empty".to_owned(),
                verb: DiffVerb::Edit,
                status: DiffCardStatus::Done,
                replace_all: false,
                stats: DiffStats::default(),
                files: vec![empty_file],
                output: Some("No changes needed".to_owned()),
                raw_args: serde_json::to_string_pretty(&json!({
                    "path": "src/empty.rs",
                    "old_string": "x",
                    "new_string": "x"
                }))
                .unwrap_or_default(),
            },
            // 11: 360 px preview card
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
        ];

        DiffsSamples {
            cards,
            closed: HashSet::new(),
            raw_open,
            show_all: HashSet::new(),
        }
    }

    pub fn toggle_open(&mut self, idx: usize) {
        if !self.closed.remove(&idx) {
            self.closed.insert(idx);
        }
    }

    pub fn toggle_raw(&mut self, idx: usize) {
        if !self.raw_open.remove(&idx) {
            self.raw_open.insert(idx);
        }
    }

    pub fn expand_file(&mut self, card_idx: usize, file_idx: usize) {
        self.show_all.insert((card_idx, file_idx));
    }

    fn render_card<M: 'static>(
        &self,
        theme: &Theme,
        idx: usize,
        min_code_width: f32,
        map_mut: impl Fn(&mut M) -> &mut DiffsSamples + Copy + 'static,
    ) -> El {
        let data = &self.cards[idx];
        let open = !self.closed.contains(&idx);
        let raw_open = self.raw_open.contains(&idx);
        let show_all_files: Vec<bool> = (0..data.files.len())
            .map(|fi| self.show_all.contains(&(idx, fi)))
            .collect();
        diff_card(
            theme,
            DiffCardView {
                data,
                open,
                raw_open,
                show_all_files: &show_all_files,
                touch: false,
                min_code_width,
            },
            move |state: &mut M| map_mut(state).toggle_open(idx),
            move |state: &mut M| map_mut(state).toggle_raw(idx),
            move |state: &mut M, file_idx| map_mut(state).expand_file(idx, file_idx),
        )
    }

    pub fn cards_view<M: 'static>(
        &self,
        theme: &Theme,
        map_mut: impl Fn(&mut M) -> &mut DiffsSamples + Copy + 'static,
    ) -> El {
        let labels = [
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
        let mut out = col().w_full().gap(space::L);
        for (idx, label) in labels.iter().enumerate() {
            let is_narrow = idx == 11;
            let card = self.render_card(theme, idx, if is_narrow { 320.0 } else { 880.0 }, map_mut);
            let holder = if is_narrow {
                col().w(360.0).max_w(360.0).child(card)
            } else {
                col().w_full().child(card)
            };
            out = out.child(
                col()
                    .w_full()
                    .gap(space::XS)
                    .child(
                        text(*label)
                            .font(theme.text(size::SMALL, 500.0))
                            .color(theme.muted),
                    )
                    .child(holder),
            );
        }
        out
    }
}

/// Embeddable "Diffs" section inside the main gallery.
pub fn view(g: &super::Gallery, theme: &Theme) -> El {
    let body = g
        .diffs
        .cards_view(theme, |gallery: &mut super::Gallery| &mut gallery.diffs);
    col()
        .w_full()
        .gap(space::M)
        .child(
            text("Diffs")
                .font(theme.text(size::UI, 600.0))
                .color(theme.fg),
        )
        .child(body)
}

/// Standalone scrollable Diffs gallery page (used by headless tests and `--diffs`).
pub fn standalone_view(samples: &DiffsSamples, cx: &mut Cx<DiffsSamples>) -> El {
    let theme = Theme::new(cx.env().system_dark);
    let (w, _) = cx.window_size();
    let max_w = w.clamp(320.0, 920.0);
    let page = col()
        .w(max_w)
        .px(if w <= 400.0 { space::XS } else { space::XL })
        .py(space::L)
        .gap(space::L)
        .child(
            row().w_full().center_y().child(
                text("Diffs")
                    .font(theme.text(size::TITLE, 600.0))
                    .color(theme.fg),
            ),
        )
        .child(samples.cards_view(&theme, |s: &mut DiffsSamples| s));
    col().w_full().h_full().fill(theme.canvas).child(
        col()
            .key("diffs-gallery")
            .w_full()
            .h_full()
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .items_center()
            .child(page),
    )
}
