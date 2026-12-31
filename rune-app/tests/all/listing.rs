use std::path::Path;

// Support modules live in subfolders (`*_support/mod.rs`, `support/`, `status_bar_common/`)
// so every top-level `tests/*.rs` file is a test module.
#[test]
fn every_integration_test_file_is_registered() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let main_rs = std::fs::read_to_string(manifest_dir.join("tests/all/main.rs"))
        .expect("read tests/all/main.rs");
    let cargo_toml =
        std::fs::read_to_string(manifest_dir.join("Cargo.toml")).expect("read Cargo.toml");

    let active_main_lines: Vec<&str> = main_rs
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("//"))
        .collect();
    let active_cargo_lines: Vec<&str> = cargo_toml
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .collect();

    let mut missing = Vec::new();
    let mut duplicated = Vec::new();
    for entry in std::fs::read_dir(manifest_dir.join("tests")).expect("read tests dir") {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .expect("utf8 filename");
        let main_pat = format!("\"../{name}\"");
        let cargo_pat = format!("path = \"tests/{name}\"");
        let in_main = active_main_lines.iter().any(|l| l.contains(&main_pat));
        let in_cargo = active_cargo_lines.iter().any(|l| l.contains(&cargo_pat));
        if !in_main && !in_cargo {
            missing.push(name.to_owned());
        } else if in_main && in_cargo {
            duplicated.push(name.to_owned());
        }
    }

    assert!(
        missing.is_empty(),
        "unregistered tests/*.rs files (add to tests/all/main.rs or Cargo.toml [[test]]): {missing:?}"
    );
    assert!(
        duplicated.is_empty(),
        "tests/*.rs files registered in both tests/all/main.rs and Cargo.toml: {duplicated:?}"
    );
}

/// Headless tests answer file dialogs themselves, so only this one sees a desktop build whose `+`
/// button answers "file dialogs need Rune's native-file-dialog feature" (mailbox #420).
#[test]
fn desktop_builds_have_file_dialogs_and_every_rune_line_the_same_revision() {
    let manifest = include_str!("../../Cargo.toml");
    let desktop = manifest
        .split_once(
            "[target.'cfg(not(any(target_os = \"ios\", target_os = \"android\")))'.dependencies]\n",
        )
        .expect("no desktop dependencies")
        .1;
    let desktop = desktop.split("\n[").next().unwrap_or_default();
    assert!(
        desktop
            .lines()
            .any(|line| line.starts_with("rune = ") && line.contains("\"native-file-dialog\"")),
        "`rune` lacks `native-file-dialog` on desktop"
    );

    let pins: std::collections::BTreeSet<&str> = manifest
        .lines()
        .filter(|line| line.starts_with("rune") && line.contains("git = "))
        .filter_map(|line| line.split("rev = \"").nth(1)?.split('"').next())
        .collect();
    assert_eq!(
        pins.len(),
        1,
        "Rune lines with different revisions: {pins:?}"
    );
}
