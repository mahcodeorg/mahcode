use std::path::Path;

const SUPPORT_ONLY: &[&str] = &[];

#[test]
fn every_integration_test_file_is_registered() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let main_rs = std::fs::read_to_string(manifest_dir.join("tests/all/main.rs"))
        .expect("read tests/all/main.rs");
    let cargo_toml =
        std::fs::read_to_string(manifest_dir.join("Cargo.toml")).expect("read Cargo.toml");

    let mut missing = Vec::new();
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
        if SUPPORT_ONLY.contains(&name) {
            continue;
        }
        let in_main = main_rs.contains(&format!("\"../{name}\""));
        let in_cargo = cargo_toml.contains(&format!("path = \"tests/{name}\""));
        if !in_main && !in_cargo {
            missing.push(name.to_owned());
        }
    }

    assert!(
        missing.is_empty(),
        "unregistered tests/*.rs files (add to tests/all/main.rs or Cargo.toml [[test]]): {missing:?}"
    );
}
