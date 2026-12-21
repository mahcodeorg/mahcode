//! Unit tests for [`crate::files_index`].

use std::fs;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tempfile::TempDir;

use crate::files_index::{
    FILE_SEARCH_DEFAULT_LIMIT, FILE_SEARCH_MAX_LIMIT, FileMatch, FileMatchKind, FilesIndexCache,
    clamp_limit, search_entries, walk_workspace,
};

#[test]
fn walk_respects_gitignore_hidden_and_collects_dirs() {
    let dir = TempDir::new().expect("tempdir");
    let root = dir.path();

    // No .git directory — require_git(false) must still honor .gitignore.
    fs::write(root.join(".gitignore"), "ignored.txt\nignored_dir/\n").expect("write gitignore");
    fs::write(root.join("ignored.txt"), "skip").expect("write ignored");
    fs::create_dir_all(root.join("ignored_dir")).expect("mkdir ignored_dir");
    fs::write(root.join("ignored_dir/inside.rs"), "skip").expect("write inside");

    // Hidden files/dirs and .git/ must be skipped.
    fs::write(root.join(".env"), "SECRET=1").expect("write .env");
    fs::create_dir_all(root.join(".hidden")).expect("mkdir .hidden");
    fs::write(root.join(".hidden/file.rs"), "skip").expect("write hidden file");
    fs::create_dir_all(root.join(".git")).expect("mkdir .git");
    fs::write(root.join(".git/HEAD"), "ref: refs/heads/main").expect("write HEAD");

    // Visible files and directories.
    fs::write(root.join("README.md"), "hi").expect("write README");
    fs::create_dir_all(root.join("src/nested")).expect("mkdir src/nested");
    fs::write(root.join("src/lib.rs"), "").expect("write lib.rs");
    fs::write(root.join("src/nested/tax.rs"), "").expect("write tax.rs");

    let walked = walk_workspace(root, 1_000);
    assert!(!walked.truncated);

    let mut paths: Vec<(String, FileMatchKind)> = walked
        .entries
        .into_iter()
        .map(|e| (e.path, e.kind))
        .collect();
    paths.sort_by(|a, b| a.0.cmp(&b.0));

    assert_eq!(
        paths,
        vec![
            ("README.md".to_string(), FileMatchKind::File),
            ("src".to_string(), FileMatchKind::Dir),
            ("src/lib.rs".to_string(), FileMatchKind::File),
            ("src/nested".to_string(), FileMatchKind::Dir),
            ("src/nested/tax.rs".to_string(), FileMatchKind::File),
        ]
    );
}

#[test]
fn walk_respects_entry_cap_and_marks_truncated() {
    let dir = TempDir::new().expect("tempdir");
    for i in 0..10 {
        fs::write(dir.path().join(format!("file_{i}.txt")), "").expect("write file");
    }

    let walked = walk_workspace(dir.path(), 4);
    assert_eq!(walked.entries.len(), 4);
    assert!(walked.truncated);
}

#[test]
fn fuzzy_ranking_orders_basename_boundaries_and_ties() {
    let entries = vec![
        FileMatch {
            path: "tax/readme.md".to_string(),
            kind: FileMatchKind::File,
        },
        FileMatch {
            path: "src/syntax.rs".to_string(),
            kind: FileMatchKind::File,
        },
        FileMatch {
            path: "src/t_a_x.rs".to_string(),
            kind: FileMatchKind::File,
        },
        FileMatch {
            path: "src/my_tax.rs".to_string(),
            kind: FileMatchKind::File,
        },
        FileMatch {
            path: "src/tax.rs".to_string(),
            kind: FileMatchKind::File,
        },
        FileMatch {
            path: "src/camelTax.rs".to_string(),
            kind: FileMatchKind::File,
        },
        FileMatch {
            path: "src/other.rs".to_string(),
            kind: FileMatchKind::File,
        },
    ];

    let results = search_entries(&entries, Some("tax"), 50);
    let paths: Vec<&str> = results.iter().map(|e| e.path.as_str()).collect();

    // `other.rs` does not match at all.
    assert!(!paths.contains(&"src/other.rs"));
    // Basename contiguous + word-boundary shortest path comes first.
    assert_eq!(paths[0], "src/tax.rs");
    // Word-boundary contiguous matches beat non-boundary (`syntax.rs`) and non-contiguous (`t_a_x.rs`).
    let pos_my_tax = paths.iter().position(|&p| p == "src/my_tax.rs").unwrap();
    let pos_camel = paths.iter().position(|&p| p == "src/camelTax.rs").unwrap();
    let pos_tax_dir = paths.iter().position(|&p| p == "tax/readme.md").unwrap();
    let pos_syntax = paths.iter().position(|&p| p == "src/syntax.rs").unwrap();
    let pos_split = paths.iter().position(|&p| p == "src/t_a_x.rs").unwrap();

    assert!(pos_my_tax < pos_syntax);
    assert!(pos_camel < pos_syntax);
    assert!(pos_my_tax < pos_split);
    // Any basename match beats directory-only match.
    assert!(pos_syntax < pos_tax_dir);
    assert!(pos_split < pos_tax_dir);
}

#[test]
fn fuzzy_tie_breaks_by_length_then_lexicographic() {
    let entries = vec![
        FileMatch {
            path: "bb/tax.rs".to_string(),
            kind: FileMatchKind::File,
        },
        FileMatch {
            path: "aa/tax.rs".to_string(),
            kind: FileMatchKind::File,
        },
        FileMatch {
            path: "a/tax.rs".to_string(),
            kind: FileMatchKind::File,
        },
    ];

    let results = search_entries(&entries, Some("tax"), 50);
    let paths: Vec<&str> = results.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(paths, vec!["a/tax.rs", "aa/tax.rs", "bb/tax.rs"]);
}

#[test]
fn empty_query_sorts_by_depth_then_path() {
    let entries = vec![
        FileMatch {
            path: "src/b/c.rs".to_string(),
            kind: FileMatchKind::File,
        },
        FileMatch {
            path: "z.txt".to_string(),
            kind: FileMatchKind::File,
        },
        FileMatch {
            path: "src/a.rs".to_string(),
            kind: FileMatchKind::File,
        },
        FileMatch {
            path: "a.txt".to_string(),
            kind: FileMatchKind::File,
        },
        FileMatch {
            path: "src".to_string(),
            kind: FileMatchKind::Dir,
        },
    ];

    let results_none = search_entries(&entries, None, 50);
    let results_empty = search_entries(&entries, Some("   "), 50);
    let expected = vec!["a.txt", "src", "z.txt", "src/a.rs", "src/b/c.rs"];
    assert_eq!(
        results_none.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(),
        expected
    );
    assert_eq!(
        results_empty.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(),
        expected
    );
}

#[test]
fn limit_clamping_behaves_per_contract() {
    assert_eq!(clamp_limit(None), FILE_SEARCH_DEFAULT_LIMIT);
    assert_eq!(clamp_limit(Some(0)), 1);
    assert_eq!(clamp_limit(Some(1)), 1);
    assert_eq!(clamp_limit(Some(42)), 42);
    assert_eq!(clamp_limit(Some(200)), FILE_SEARCH_MAX_LIMIT);
    assert_eq!(clamp_limit(Some(999)), FILE_SEARCH_MAX_LIMIT);
}

#[test]
fn cache_hits_within_ttl_and_refreshes_after_ttl() {
    let dir = TempDir::new().expect("tempdir");
    fs::write(dir.path().join("first.rs"), "").expect("write first");

    let now = Arc::new(Mutex::new(Instant::now()));
    let clock_ref = Arc::clone(&now);
    let cache = FilesIndexCache::with_ttl_and_clock(
        Duration::from_secs(30),
        Arc::new(move || *clock_ref.lock().expect("clock lock")),
    );

    let first_snap = cache.get_or_build("ws-1", dir.path());
    assert_eq!(first_snap.len(), 1);
    assert_eq!(first_snap[0].path, "first.rs");

    // Add a new file while still within TTL -> cached result is returned.
    fs::write(dir.path().join("second.rs"), "").expect("write second");
    *now.lock().expect("clock lock") += Duration::from_secs(29);
    let hit_snap = cache.get_or_build("ws-1", dir.path());
    assert_eq!(hit_snap.len(), 1);

    // Advance past TTL -> cache refreshes and picks up second.rs.
    *now.lock().expect("clock lock") += Duration::from_secs(2);
    let refreshed_snap = cache.get_or_build("ws-1", dir.path());
    let mut paths: Vec<&str> = refreshed_snap.iter().map(|e| e.path.as_str()).collect();
    paths.sort();
    assert_eq!(paths, vec!["first.rs", "second.rs"]);
}

#[test]
fn search_entries_ranks_correctly_over_large_fixture() {
    let mut entries: Vec<FileMatch> = (0..5_000)
        .map(|i| FileMatch {
            path: format!("pkg/module_{:02}/item_{i:04}.rs", i % 50),
            kind: FileMatchKind::File,
        })
        .collect();
    entries.push(FileMatch {
        path: "tax/overview.md".to_string(),
        kind: FileMatchKind::File,
    });
    entries.push(FileMatch {
        path: "src/billing/tax_calc.rs".to_string(),
        kind: FileMatchKind::File,
    });
    entries.push(FileMatch {
        path: "src/tax.rs".to_string(),
        kind: FileMatchKind::File,
    });

    let results = search_entries(&entries, Some("tax"), 10);
    assert!(!results.is_empty());
    assert!(results.len() <= 10);
    assert_eq!(results[0].path, "src/tax.rs");
    let pos_calc = results
        .iter()
        .position(|e| e.path == "src/billing/tax_calc.rs")
        .expect("tax_calc.rs present");
    let pos_dir = results
        .iter()
        .position(|e| e.path == "tax/overview.md")
        .expect("tax/overview.md present");
    assert!(pos_calc < pos_dir);
}
