use super::lines::DiffKind;
use super::patch::{FileStatus, parse_patch};

const MULTI: &str = "diff --git a/src/a.ts b/src/a.ts
index 111..222 100644
--- a/src/a.ts
+++ b/src/a.ts
@@ -1,3 +1,3 @@
 one
-two
+TWO
 three
@@ -10,2 +10,3 @@ function f() {
 ten
+ten-and-a-half
 eleven
diff --git a/new.md b/new.md
new file mode 100644
--- /dev/null
+++ b/new.md
@@ -0,0 +1,2 @@
+# Title
+body
";

#[test]
fn parses_multiple_files_hunks_and_line_numbers() {
    let files = parse_patch(MULTI);
    assert_eq!(files.len(), 2);
    let (a, b) = (&files[0], &files[1]);
    assert_eq!(a.old_path.as_deref(), Some("src/a.ts"));
    assert_eq!(a.new_path.as_deref(), Some("src/a.ts"));
    assert_eq!(a.status, FileStatus::Modified);
    assert!(a.line_numbers);
    assert_eq!(a.hunks.len(), 2);
    let first: Vec<_> = a.hunks[0]
        .lines
        .iter()
        .map(|l| (l.kind, l.old_no, l.new_no))
        .collect();
    assert_eq!(
        first,
        vec![
            (DiffKind::Context, Some(1), Some(1)),
            (DiffKind::Del, Some(2), None),
            (DiffKind::Add, None, Some(2)),
            (DiffKind::Context, Some(3), Some(3)),
        ]
    );
    assert_eq!(a.hunks[0].skipped_before, Some(0));
    assert_eq!(a.hunks[1].old_start, 10);
    assert_eq!(a.hunks[1].skipped_before, Some(6));
    assert_eq!(a.hunks[1].lines[1].kind, DiffKind::Add);
    assert_eq!(a.hunks[1].lines[1].new_no, Some(11));

    assert_eq!(b.old_path, None);
    assert_eq!(b.new_path.as_deref(), Some("new.md"));
    assert_eq!(b.status, FileStatus::Added);
    assert!(b.hunks[0].lines.iter().all(|l| l.kind == DiffKind::Add));
}

#[test]
fn treats_dash_deletion_inside_unfinished_hunk_as_removed_line() {
    let files = parse_patch("--- a/x\n+++ b/x\n@@ -1,2 +1,1 @@\n--- old rule\n keep\n");
    assert_eq!(files.len(), 1);
    let lines: Vec<_> = files[0].hunks[0]
        .lines
        .iter()
        .map(|l| (l.kind, l.text.as_str()))
        .collect();
    assert_eq!(
        lines,
        vec![(DiffKind::Del, "-- old rule"), (DiffKind::Context, "keep")]
    );
}

#[test]
fn accepts_bare_plus_minus_lines_without_headers() {
    let files = parse_patch("-old\n+new\n same");
    assert_eq!(files.len(), 1);
    let file = &files[0];
    assert!(!file.line_numbers);
    let kinds: Vec<_> = file.hunks[0].lines.iter().map(|l| l.kind).collect();
    assert_eq!(kinds, vec![DiffKind::Del, DiffKind::Add, DiffKind::Context]);
    assert_eq!(file.hunks[0].lines[0].old_no, None);
}

#[test]
fn skips_no_newline_marker_and_keeps_stripped_blank_context() {
    let files = parse_patch("@@ -1,3 +1,3 @@\n a\n\n-b\n\\ No newline at end of file\n+c\n");
    assert_eq!(files.len(), 1);
    let kinds: Vec<_> = files[0].hunks[0].lines.iter().map(|l| l.kind).collect();
    assert_eq!(
        kinds,
        vec![
            DiffKind::Context,
            DiffKind::Context,
            DiffKind::Del,
            DiffKind::Add
        ]
    );
}

#[test]
fn parses_envelope_update_add_delete_and_move() {
    let text = [
        "*** Begin Patch",
        "*** Update File: src/lib.rs",
        "@@ fn main",
        " fn main() {",
        "-    old();",
        "+    new();",
        " }",
        "*** Add File: docs/new.md",
        "+hello",
        "*** Delete File: gone.txt",
        "*** Update File: a.txt",
        "*** Move to: b.txt",
        "@@",
        "-x",
        "+y",
        "*** End Patch",
    ]
    .join("\n");
    let files = parse_patch(&text);
    let summary: Vec<_> = files
        .iter()
        .map(|f| (f.status, f.old_path.as_deref(), f.new_path.as_deref()))
        .collect();
    assert_eq!(
        summary,
        vec![
            (FileStatus::Modified, Some("src/lib.rs"), Some("src/lib.rs")),
            (FileStatus::Added, None, Some("docs/new.md")),
            (FileStatus::Deleted, Some("gone.txt"), None),
            (FileStatus::Renamed, Some("a.txt"), Some("b.txt")),
        ]
    );
    assert!(!files[0].line_numbers);
    let kinds: Vec<_> = files[0].hunks[0].lines.iter().map(|l| l.kind).collect();
    assert_eq!(
        kinds,
        vec![
            DiffKind::Context,
            DiffKind::Del,
            DiffKind::Add,
            DiffKind::Context
        ]
    );
    assert!(files[2].hunks.is_empty());
}

#[test]
fn parses_deleted_and_renamed_unified_diffs() {
    let deleted = "diff --git a/old.rs b/old.rs\ndeleted file mode 100644\n--- a/old.rs\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-fn x() {}\n";
    let d_files = parse_patch(deleted);
    assert_eq!(d_files[0].status, FileStatus::Deleted);
    assert_eq!(d_files[0].new_path, None);

    let renamed = "diff --git a/a.rs b/b.rs\nsimilarity index 90%\nrename from a.rs\nrename to b.rs\n--- a/a.rs\n+++ b/b.rs\n@@ -1,1 +1,1 @@\n-x\n+y\n";
    let r_files = parse_patch(renamed);
    assert_eq!(r_files[0].status, FileStatus::Renamed);
    assert_eq!(r_files[0].old_path.as_deref(), Some("a.rs"));
    assert_eq!(r_files[0].new_path.as_deref(), Some("b.rs"));
}

#[test]
fn does_not_panic_on_empty_truncated_or_malformed_patches() {
    assert!(parse_patch("").is_empty());
    assert!(parse_patch("*** Begin Patch").is_empty());
    assert!(parse_patch("*** Begin Patch\n*** Update File: \n+x").is_empty());
    let wrong_counts = parse_patch("--- a/f\n+++ b/f\n@@ -1,999 +1,0 @@\n-a\n+b\n");
    assert_eq!(wrong_counts.len(), 1);
    assert_eq!(wrong_counts[0].hunks[0].lines.len(), 2);

    let truncated = parse_patch("diff --git a/f\n@@ -1,");
    assert_eq!(truncated.len(), 1);
    assert!(!truncated[0].line_numbers);

    let huge = parse_patch("@@ -99999999999999999999999999,1 +1,1 @@\n-a\n+b\n");
    assert_eq!(huge.len(), 1);
    assert!(!huge[0].line_numbers);
}

#[test]
fn open_hunk_zero_length_at_start_counts_skipped_lines_correctly() {
    let files = parse_patch("@@ -0,0 +1 @@\n+new\n@@ -4 +5 @@\n-d\n+e\n");
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].hunks[0].skipped_before, Some(0));
    assert_eq!(files[0].hunks[1].skipped_before, Some(3));
}

#[test]
fn empty_header_paths_give_no_diff() {
    assert!(parse_patch("--- \n+++ ").is_empty());
}
